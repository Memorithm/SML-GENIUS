//! Learn whether a source-local transfer reformulation preserves its directed
//! fact. A finite, declared ANF basis is qualified against an independent
//! closed-fragment reader. This is not a full-document or answer admission.
use super::{
    grounded_problem::inventory,
    relation_frames::{suggest, Direction},
};
use serde::Serialize;
use sml_core::tutor::{
    hash::Digest,
    partial_anf_projection::{predict, verify, LocalVerdict},
};
use std::collections::BTreeSet;

const COLS: usize = 64; // all monomials of six independently supplied cue bits
const BUDGET: usize = 100_000;
const MAX_PAIRS: usize = 128;

#[derive(Clone, Debug)]
pub struct Pair {
    pub family: u64,
    pub before: String,
    pub after: String,
}
#[derive(Clone, Debug, Eq, PartialEq)]
struct Surface {
    actor: String,
    peer: String,
    amount: u64,
    item: String,
    direction: Direction,
    present: bool,
}
#[derive(Clone, Debug, Eq, PartialEq)]
struct Fact {
    giver: String,
    receiver: String,
    amount: u64,
    item: String,
    present: bool,
}
#[derive(Clone, Debug, Serialize)]
pub struct Receipt {
    pub before_sha256: String,
    pub after_sha256: String,
    pub profile: u8,
    pub independent_equivalence: bool,
    pub learned_equivalence: Option<bool>,
    pub admissible: bool,
}
#[derive(Debug)]
pub struct Tutor {
    rows: Vec<(u128, bool)>,
    families: BTreeSet<u64>,
    sources: BTreeSet<String>,
}
fn digest(s: &str) -> String {
    Digest::of(s.as_bytes()).to_hex()
}
fn proposed(p: &str) -> Option<Surface> {
    // Use the reader's actual observation and local role-binding path.
    // Question adds no quantity and does not resolve any participant.
    let q = "How many items?";
    let inv = inventory(q, p).ok()?;
    let frames = suggest(q, p, &inv);
    let [b] = frames.local_bindings.as_slice() else {
        return None;
    };
    if !b.named_roles || frames.coverage.budget_exhausted || !inv.unparsed.is_empty() {
        return None;
    }
    let raw = |s: super::super::Span| s.text(q, p).ok().map(str::to_owned);
    Some(Surface {
        actor: raw(b.actor)?,
        peer: raw(b.peer)?,
        amount: raw(b.quantity)?.parse().ok()?,
        item: raw(b.item)?,
        direction: b.direction,
        present: match raw(b.predicate)?.as_str() {
            "gives" | "receives" => true,
            "gave" | "received" => false,
            _ => return None,
        },
    })
}
fn name(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() > 1 && b[0].is_ascii_uppercase() && b[1..].iter().all(u8::is_ascii_lowercase)
}
fn noun(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase())
}
/// Independent complete local clause grammar; no reader tokenizer or inventory.
/// Unknown modifiers, additional premises, pronouns and incomplete clauses refuse.
fn witness(p: &str) -> Option<Fact> {
    if p.len() > 1024 || !p.is_ascii() || p.trim() != p {
        return None;
    }
    let body = p.strip_suffix('.')?;
    let w: Vec<_> = body.split_ascii_whitespace().collect();
    let (a, v, n, item, b, received) = match w.as_slice() {
        [a, v, n, item, link, b]
            if matches!(
                (*v, *link),
                ("gave" | "gives", "to") | ("received" | "receives", "from")
            ) =>
        {
            (*a, *v, *n, *item, *b, matches!(*v, "received" | "receives"))
        }
        [a, v, b, n, item] if matches!(*v, "gave" | "gives") => (*a, *v, *n, *item, *b, false),
        _ => return None,
    };
    let present = matches!(v, "gives" | "receives");
    if !name(a)
        || !name(b)
        || a == b
        || !noun(item)
        || n.is_empty()
        || !n.bytes().all(|x| x.is_ascii_digit())
        || n.len() > 12
    {
        return None;
    }
    let amount = n.parse().ok()?;
    let (giver, receiver) = if received { (b, a) } else { (a, b) };
    Some(Fact {
        giver: giver.into(),
        receiver: receiver.into(),
        amount,
        item: item.into(),
        present,
    })
}
fn normalize(s: &Surface) -> Option<Fact> {
    let (a, b) = match s.direction {
        Direction::ActorToPeer => (&s.actor, &s.peer),
        Direction::PeerToActor => (&s.peer, &s.actor),
        Direction::Unordered => return None,
    };
    Some(Fact {
        giver: a.clone(),
        receiver: b.clone(),
        amount: s.amount,
        item: s.item.clone(),
        present: s.present,
    })
}
fn profile(a: &Surface, b: &Surface) -> u8 {
    let swap = a.actor == b.peer && a.peer == b.actor;
    let same = a.actor == b.actor && a.peer == b.peer;
    u8::from(swap)
        | u8::from(a.direction != b.direction) << 1
        | u8::from(a.amount == b.amount) << 2
        | u8::from(a.item == b.item) << 3
        | u8::from(same || swap) << 4
        | u8::from(a.present == b.present) << 5
}
fn features(v: u8) -> u128 {
    // Boolean polynomial basis rather than a hard-coded equivalence rule.
    (0u8..64).fold(0, |bits, m| bits | (u128::from(v & m == m) << m))
}
fn assess(pair: &Pair) -> Option<(u8, bool)> {
    let a = proposed(&pair.before)?;
    let b = proposed(&pair.after)?;
    let wa = witness(&pair.before)?;
    let wb = witness(&pair.after)?;
    // Refuse a disagreement before teaching. Exact local fact, not numeric answer.
    if normalize(&a)? != wa || normalize(&b)? != wb {
        return None;
    }
    Some((profile(&a, &b), wa == wb))
}
impl Tutor {
    /// The caller supplies only the explicitly authorized training partition.
    /// No historical quantities or answer labels enter this native learner.
    pub fn fit(train: &[Pair]) -> Option<Self> {
        if train.is_empty() || train.len() > MAX_PAIRS {
            return None;
        }
        let mut rows = Vec::new();
        let mut families = BTreeSet::new();
        let mut sources = BTreeSet::new();
        for p in train {
            let (f, y) = assess(p)?;
            if p.family == 0 {
                return None;
            }
            families.insert(p.family);
            sources.extend([digest(&p.before), digest(&p.after)]);
            rows.push((features(f), y));
        }
        // Contradictory samples are refused, not averaged.
        if matches!(
            predict(COLS, &rows, 0, BUDGET),
            LocalVerdict::Inconsistent { .. } | LocalVerdict::Incomplete
        ) {
            return None;
        }
        Some(Self {
            rows,
            families,
            sources,
        })
    }
    pub fn examine(&self, p: &Pair) -> Option<Receipt> {
        if self.families.contains(&p.family) || p.family == 0 {
            return None;
        }
        let before = digest(&p.before);
        let after = digest(&p.after);
        if self.sources.contains(&before) || self.sources.contains(&after) {
            return None;
        }
        let (f, oracle) = assess(p)?;
        let bit = features(f);
        let result = predict(COLS, &self.rows, bit, BUDGET);
        let prediction = match result {
            LocalVerdict::Entailed { value, .. } if verify(COLS, &self.rows, bit, result) => {
                Some(value)
            }
            _ => None,
        };
        Some(Receipt {
            before_sha256: before,
            after_sha256: after,
            profile: f,
            independent_equivalence: oracle,
            learned_equivalence: prediction,
            admissible: false,
        })
    }
}

/// Bounded local equality saturation over the alternatives supplied by a
/// caller. Only learned AND independently checked equalities may merge.
/// Each union is checked for semantic consistency against all members.
/// No general substitution or contextual congruence is assumed.
pub fn saturate(tutor: &Tutor, family: u64, clauses: &[String]) -> Option<Vec<Vec<usize>>> {
    if clauses.is_empty() || clauses.len() > 16 {
        return None;
    }
    let facts: Vec<_> = clauses.iter().map(|s| witness(s)).collect::<Option<_>>()?;
    let mut groups: Vec<Vec<usize>> = (0..clauses.len()).map(|i| vec![i]).collect();
    for i in 0..clauses.len() {
        for j in i + 1..clauses.len() {
            let pair = Pair {
                family,
                before: clauses[i].clone(),
                after: clauses[j].clone(),
            };
            let r = tutor.examine(&pair)?;
            if r.learned_equivalence != Some(true) || !r.independent_equivalence {
                continue;
            }
            let a = groups.iter().position(|g| g.contains(&i))?;
            let b = groups.iter().position(|g| g.contains(&j))?;
            if a == b {
                continue;
            }
            if groups[a]
                .iter()
                .any(|&x| groups[b].iter().any(|&y| facts[x] != facts[y]))
            {
                return None;
            }
            let added = groups.remove(b);
            let dst = if b < a { a - 1 } else { a };
            groups[dst].extend(added);
            groups[dst].sort_unstable();
        }
    }
    groups.sort_unstable();
    Some(groups)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn panel(
        family: u64,
        a: &str,
        b: &str,
        c: &str,
        amount: u64,
        item: &str,
        other: &str,
    ) -> Vec<Pair> {
        let before = format!("{a} gave {amount} {item} to {b}.");
        let mut rows = Vec::new();
        for (x, y) in [(a, b), (b, a), (a, c)] {
            for received in [false, true] {
                for n in [amount, amount + 1] {
                    for i in [item, other] {
                        let after = if received {
                            format!("{x} received {n} {i} from {y}.")
                        } else {
                            format!("{x} gave {n} {i} to {y}.")
                        };
                        for present in [false, true] {
                            let after = if present {
                                after
                                    .replace("received", "receives")
                                    .replace("gave", "gives")
                            } else {
                                after.clone()
                            };
                            rows.push(Pair {
                                family,
                                before: before.clone(),
                                after,
                            });
                        }
                    }
                }
            }
        }
        rows
    }
    #[test]
    fn native_anf_learns_source_checked_transformation_profiles() {
        let fit = panel(1, "Ada", "Bea", "Clara", 3, "rings", "books");
        let tutor = Tutor::fit(&fit).unwrap();
        let held = panel(2, "Dora", "Eva", "Fiona", 7, "apples", "pens");
        let mut equal = 0;
        for row in &held {
            let r = tutor.examine(row).unwrap();
            assert_eq!(r.learned_equivalence, Some(r.independent_equivalence));
            assert!(!r.admissible);
            equal += usize::from(r.independent_equivalence);
        }
        assert_eq!(equal, 2);
        assert!(tutor.examine(&fit[0]).is_none());
    }
    #[test]
    fn incomplete_native_fit_abstains_and_source_overlap_is_refused() {
        let fit = panel(1, "Ada", "Bea", "Clara", 3, "rings", "books");
        let tutor = Tutor::fit(&fit[..1]).unwrap();
        let held = panel(2, "Dora", "Eva", "Fiona", 7, "apples", "pens");
        assert_eq!(
            tutor.examine(&held[0]).unwrap().learned_equivalence,
            Some(true)
        );
        assert_eq!(tutor.examine(&held[1]).unwrap().learned_equivalence, None);
        let mut overlap = fit[0].clone();
        overlap.family = 3;
        assert!(tutor.examine(&overlap).is_none());
    }
    #[test]
    fn rejects_scope_loss_and_counterfact_even_when_amount_equal() {
        let fit = panel(1, "Ada", "Bea", "Clara", 3, "rings", "books");
        let t = Tutor::fit(&fit).unwrap();
        let row = |after: &str| Pair {
            family: 2,
            before: "Dora gave 7 apples to Eva.".into(),
            after: after.into(),
        };
        assert_eq!(
            t.examine(&row("Eva received 7 apples from Dora."))
                .unwrap()
                .learned_equivalence,
            Some(true)
        );
        assert_eq!(
            t.examine(&row("Eva gave 7 apples to Dora."))
                .unwrap()
                .learned_equivalence,
            Some(false)
        );
        assert_eq!(
            t.examine(&row("Eva receives 7 apples from Dora."))
                .unwrap()
                .learned_equivalence,
            Some(false)
        );
        assert!(t
            .examine(&row("Eva received 7 apples from Dora yesterday."))
            .is_none());
        assert!(t
            .examine(&row("Eva received 7 apples from Dora. She ate 2 apples."))
            .is_none());
    }
    #[test]
    fn bounded_saturation_keeps_opposite_roles_and_time_separate() {
        let fit = panel(1, "Ada", "Bea", "Clara", 3, "rings", "books");
        let tutor = Tutor::fit(&fit).unwrap();
        let clauses = [
            "Dora gave 7 apples to Eva.",
            "Eva received 7 apples from Dora.",
            "Dora gave Eva 7 apples.",
            "Eva gave 7 apples to Dora.",
            "Eva receives 7 apples from Dora.",
            "Dora gave 8 apples to Eva.",
        ]
        .map(str::to_owned);
        let got = saturate(&tutor, 2, &clauses).unwrap();
        assert_eq!(got, vec![vec![0, 1, 2], vec![3], vec![4], vec![5]]);
    }
}
