//! Small affine systems on named owners. An edge binds one subject to
//! an explicit reference, not to the immediately preceding quantity.
//! Resolve edges in either direction and check all constraints again.
use super::super::super::units::Unit;
use super::{has, text, Hit, Proof, Task, N};
use std::collections::{BTreeMap, BTreeSet};

struct Edge<'a> {
    owner: &'a str,
    reference: &'a str,
    scale: N,
    offset: N,
}
impl Edge<'_> {
    fn apply(&self, x: N) -> Option<N> {
        x.mul(self.scale)?.add(self.offset)
    }
    fn invert(&self, x: N) -> Option<N> {
        x.sub(self.offset)?.div(self.scale)
    }
}

fn operands(hit: &Hit) -> Option<(N, N)> {
    let plus = has(
        &hit.after,
        &["more", "older", "longer", "farther", "greater", "plus"],
    );
    let minus = has(
        &hit.after,
        &["less", "fewer", "younger", "shorter", "moins"],
    );
    if minus && plus {
        return None;
    }
    if hit.percent && plus != minus {
        return Some((
            if plus {
                N::ONE.add(hit.n)?
            } else {
                N::ONE.sub(hit.n)?
            },
            N::ZERO,
        ));
    }
    if hit.ratio || hit.multiplier {
        if minus || plus {
            return None;
        }
        return Some((hit.n, N::ZERO));
    }
    if plus == minus {
        return None;
    }
    Some((N::ONE, if plus { hit.n } else { hit.n.neg() }))
}
fn subject<'a>(s: &str, names: &'a BTreeSet<String>) -> Option<&'a str> {
    let mut found = s.split_whitespace().filter_map(|w| names.get(w));
    let name = found.next()?;
    found.next().is_none().then_some(name.as_str())
}
fn infer<'a>(mut values: BTreeMap<&'a str, N>, edges: &[Edge<'a>]) -> Option<BTreeMap<&'a str, N>> {
    for _ in 0..edges.len() {
        for e in edges {
            match (values.get(e.owner), values.get(e.reference)) {
                (Some(&v), None) => {
                    values.insert(e.reference, e.invert(v)?);
                }
                (None, Some(&v)) => {
                    values.insert(e.owner, e.apply(v)?);
                }
                (Some(&l), Some(&r)) if l != e.apply(r)? => return None,
                _ => (),
            }
        }
    }
    Some(values)
}
pub(super) fn solve(q: &str, p: &str, h: &[Hit]) -> Option<Proof> {
    if h.len() > 6
        || has(
            q,
            &[
                "ago", "later", "after", "before", "next", "will", "per", "each", "après", "avant",
                "dans", "aura",
            ],
        )
        || has(
            p,
            &[
                "gave", "sold", "lost", "bought", "spent", "ago", "before", "after", "later",
                "each", "every", "per", "donne", "vend", "achète", "chaque", "par", "après",
                "avant",
            ],
        )
    {
        return None;
    }
    let ignored = [
        "the", "a", "an", "in", "if", "there", "when", "he", "she", "his", "her", "their", "they",
        "then", "together", "how", "what", "and", "on", "for", "le", "la", "un", "une", "les",
        "si", "il", "elle", "ensemble", "au", "et", "de", "dans",
    ];
    let names = text::tokenize(p)
        .into_iter()
        .filter(|w| {
            w.capital
                && !ignored.contains(&w.lower.as_str())
                && w.lower.chars().all(char::is_alphabetic)
        })
        .map(|w| w.lower)
        .collect::<BTreeSet<_>>();
    if !(2..=6).contains(&names.len()) {
        return None;
    }
    let mut edges = Vec::new();
    let mut base = BTreeMap::new();
    let mut units = BTreeSet::new();
    let mut total = None;
    let normalized = super::words(p);
    if has(
        &normalized,
        &[
            "thrice",
            "approximately",
            "either",
            "minus",
            "except",
            "weighted",
        ],
    ) {
        return None;
    }
    let spans = text::sentences(p);
    let aggregate = has(
        &normalized,
        &[
            "sum",
            "total",
            "together",
            "combined",
            "ensemble",
            "altogether",
            "somme",
        ],
    );
    let mut source = None;
    for a in h {
        let owner = subject(&a.before, &names);
        if a.sid.is_none() && !has(&a.before, &["if", "si", "have", "has", "are", "a", "sont"]) {
            return None;
        }
        if has(&a.before, &["and", "but", "et", "mais"]) && owner.is_some() && !aggregate {
            return None;
        }
        if let Some(u) = a.unit {
            units.insert((u.kind, u.factor));
            source = Some(u);
        }
        if let Some((scale, offset)) = operands(a) {
            let owner = owner?;
            let reference = subject(&a.after, &names)?;
            if reference == owner
                || scale <= N::ZERO
                || !has(&a.after, &["than", "as", "of", "que", "de", "fois"])
            {
                return None;
            }
            edges.push(Edge {
                owner,
                reference,
                scale,
                offset,
            });
        } else {
            if a.ratio
                || a.multiplier
                || !a.n.whole()
                || has(
                    &a.after,
                    &["than", "more", "less", "fewer", "que", "plus", "moins"],
                )
            {
                return None;
            }
            let statement = if let Some(i) = a.sid {
                let (lo, hi) = spans[i];
                super::words(&p[lo..hi])
            } else {
                q.to_owned()
            };
            if has(
                &statement,
                &[
                    "together",
                    "combined",
                    "total",
                    "sum",
                    "altogether",
                    "ensemble",
                    "somme",
                ],
            ) || has(
                &a.after,
                &["total", "combined", "together", "altogether", "ensemble"],
            ) || (aggregate && owner.is_none())
            {
                if total.replace(a.n).is_some() {
                    return None;
                }
            } else if base.insert(owner?, a.n).is_some() {
                return None;
            }
        }
    }
    if base.len() + usize::from(total.is_some()) != 1
        || edges.len() + 1 != names.len()
        || units.len() > 1
    {
        return None;
    }
    // With only a combined total, infer the intercept and slope of the
    // sum of an affine tree. A non-invertible system has no unique answer.
    if let Some(target) = total {
        let first = names.first()?.as_str();
        let response = |seed| {
            let part = infer(BTreeMap::from([(first, seed)]), &edges)?;
            if part.len() != names.len() {
                return None;
            }
            part.values().try_fold(N::ZERO, |z, v| z.add(*v))
        };
        let bias = response(N::ZERO)?;
        let scale = response(N::ONE)?.sub(bias)?;
        let root = target.sub(bias)?.div(scale)?;
        if response(root)? != target {
            return None;
        }
        base.insert(first, root);
    }
    let values = infer(base.clone(), &edges)?;
    if values.len() != names.len() || values.values().any(|v| !v.whole() || *v < N::ZERO) {
        return None;
    }
    let mentioned = q
        .split_whitespace()
        .filter_map(|w| names.get(w))
        .map(String::as_str)
        .collect::<Vec<_>>();
    let (answer, expr) = if has(
        q,
        &[
            "total",
            "combined",
            "together",
            "altogether",
            "ensemble",
            "tout",
        ],
    ) || q.contains("in all")
    {
        if (!mentioned.is_empty() && mentioned.iter().collect::<BTreeSet<_>>().len() != names.len())
            || has(q, &["more", "less", "than", "fewer", "plus", "moins"])
        {
            return None;
        }
        (
            values.values().try_fold(N::ZERO, |z, v| z.add(*v))?,
            "sum(owners)",
        )
    } else if has(q, &["than", "difference", "écart", "que"]) {
        let [a, b] = mentioned.as_slice() else {
            return None;
        };
        if a == b {
            return None;
        }
        let gap = values[a].sub(values[b])?;
        let amount = if has(q, &["less", "fewer", "moins"]) {
            gap.neg()
        } else if has(q, &["more", "plus"]) {
            gap
        } else {
            gap.abs()
        };
        (amount, "owner_gap")
    } else {
        let [name] = mentioned.as_slice() else {
            return None;
        };
        (values[name], "requested_owner")
    };
    let target = q
        .split_whitespace()
        .filter(|w| w.len() > 1)
        .find_map(Unit::from);
    let factor = match (source, target) {
        (Some(input), Some(output)) => input.convert(N::ONE, output)?,
        (None, Some(_)) => return None,
        _ => N::ONE,
    };
    Proof::check(
        Task::Owners,
        "owner_equations",
        answer.mul(factor)?,
        if factor == N::ONE {
            expr.to_owned()
        } else {
            format!("{expr}*({})", factor.render())
        },
        |x| {
            let x = x.div(factor)?;
            // Solve back to the anchor from a different owner. This also
            // rejects disconnected components and inconsistent cycles.
            let name = values.keys().find(|k| !base.contains_key(*k))?;
            let restored = infer(BTreeMap::from([(*name, values[name])]), &edges)?;
            if restored != values {
                return None;
            }
            let verified = match expr {
                "sum(owners)" => restored.values().try_fold(x, |z, v| z.sub(*v))?,
                "owner_gap" => restored[mentioned[0]]
                    .sub(restored[mentioned[1]])?
                    .abs()
                    .sub(x)?,
                _ => restored[mentioned[0]].sub(x)?,
            };
            Some(verified)
        },
    )
}
