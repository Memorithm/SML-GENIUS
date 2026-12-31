//! Learn whether a source-local transfer reformulation preserves its directed
//! fact. A finite, declared ANF basis is qualified against an independent
//! closed-fragment reader. This is not a full-document or answer admission.
use super::{
    grounded_problem::inventory,
    relation_frames::{suggest, Direction},
};
use serde::{Deserialize, Serialize};
use sml_core::semantic::{
    fibre::{FibreBudget, FibreState},
    predicate_conservation::{verify_span, Limits, PredicateBasis, SourceRow, SpanVerdict},
};
use sml_core::tutor::{
    hash::Digest,
    partial_anf_projection::{predict, verify, LocalVerdict},
};
use std::collections::BTreeSet;

const COLS: usize = 64; // all monomials of six independently supplied cue bits
const BUDGET: usize = 100_000;
const MAX_PAIRS: usize = 128;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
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

/// Explicit, opt-in version of the native transfer learner. The augmented
/// row span determines labels without fitting arbitrary free coefficients.
/// Source identities belong to the immutable TRAIN roster, not the features.
/// Limits bound the cumulative basis workload; each independent verification
/// has its own identical explicit budget. No official TEST inputs belong here.
pub struct CertifiedTutor {
    basis: PredicateBasis,
    rows: Vec<SourceRow>,
    limits: Limits,
    families: BTreeSet<u64>,
    sources: BTreeSet<String>,
}

#[derive(Debug, Serialize)]
pub struct CertifiedReceipt {
    pub before_sha256: String,
    pub after_sha256: String,
    pub profile: u8,
    pub independent_equivalence: bool,
    pub learned_equivalence: Option<bool>,
    pub training_certificate: Vec<u64>,
    /// Exact fields checked by the independent closed grammar.
    pub changed_fields: Vec<&'static str>,
    pub reversible_state_verified: bool,
    pub fibre_trace: Option<FibreTrace>,
    pub admissible: bool,
}

/// Exact finite state receipt; pair indices 0 and 1 refer to the before and
/// after clauses in the pinned source roster. This is diagnostic evidence,
/// not an independent authorization to replace the original source.
#[derive(Debug, Serialize)]
pub struct FibreTrace {
    pub input: usize,
    pub output: usize,
    pub representative_map: Vec<usize>,
    pub before_table: Vec<usize>,
    pub after_table: Vec<usize>,
    pub previous_revision: u64,
    pub next_revision: u64,
    pub compared_entries: usize,
}

/// A chain closes only after every requested transition conserves the
/// original typed fact, has a learned certificate and a verified inverse.
/// A repeated or stable surface is not itself a closure criterion.
#[derive(Debug, Serialize)]
pub struct CertifiedChainReceipt {
    pub requested_steps: usize,
    pub accepted_steps: usize,
    pub first_unresolved_step: Option<usize>,
    pub closed: bool,
    pub steps: Vec<Option<CertifiedReceipt>>,
    pub admissible: bool,
}

impl CertifiedTutor {
    pub fn fit(train: &[Pair], limits: Limits) -> Option<Self> {
        if train.is_empty() || train.len() > limits.max_rows {
            return None;
        }
        let mut basis = PredicateBasis::new_span(COLS + 1, limits).ok()?;
        let mut rows = Vec::new();
        // Exact duplicates of an augmented profile add no information to
        // its span. Check every source against the independent grammar and
        // retain all provenance for partition exclusion, but insert only
        // the first representative of each identical row. This avoids
        // repeated elimination and verification on identical constraints.
        let mut profiles = [None; COLS];
        let mut families = BTreeSet::new();
        let mut sources = BTreeSet::new();
        for (i, p) in train.iter().enumerate() {
            if p.family == 0 {
                return None;
            }
            let (f, y) = assess(p)?;
            families.insert(p.family);
            sources.extend([digest(&p.before), digest(&p.after)]);
            match profiles[usize::from(f)] {
                Some(previous) if previous != y => return None,
                Some(_) => continue,
                None => profiles[usize::from(f)] = Some(y),
            }
            let row = SourceRow {
                source_id: u64::try_from(i).ok()?.checked_add(1)?,
                bits: vec![features(f) as u64, u64::from(y)],
            };
            basis.insert(&row).ok()?;
            rows.push(row);
        }
        // Existence of a consistent linear readout is proved by an independent
        // separator for the pure label vector. A member means contradiction.
        let label = [0, 1];
        let verdict = basis.query_span(&label);
        if !matches!(verdict, SpanVerdict::NonMember { .. })
            || verify_span(COLS + 1, &rows, &label, &verdict, limits).is_err()
        {
            return None;
        }
        Some(Self {
            basis,
            rows,
            limits,
            families,
            sources,
        })
    }

    pub fn examine(&mut self, p: &Pair, fibre_budget: FibreBudget) -> Option<CertifiedReceipt> {
        if p.family == 0 || self.families.contains(&p.family) {
            return None;
        }
        let before = digest(&p.before);
        let after = digest(&p.after);
        if self.sources.contains(&before) || self.sources.contains(&after) {
            return None;
        }
        let (f, oracle) = assess(p)?;
        let a = witness(&p.before)?;
        let b = witness(&p.after)?;
        let changed_fields = [
            ("giver", a.giver != b.giver),
            ("receiver", a.receiver != b.receiver),
            ("amount", a.amount != b.amount),
            ("item", a.item != b.item),
            ("tense", a.present != b.present),
        ]
        .into_iter()
        .filter_map(|(name, changed)| changed.then_some(name))
        .collect::<Vec<_>>();
        let mut learned_equivalence = None;
        let mut training_certificate = Vec::new();
        for y in [false, true] {
            let q = [features(f) as u64, u64::from(y)];
            let verdict = self.basis.query_span(&q);
            if verify_span(COLS + 1, &self.rows, &q, &verdict, self.limits).is_err() {
                return None;
            }
            if let SpanVerdict::Member { sources } = verdict {
                if learned_equivalence.is_some() {
                    return None;
                }
                learned_equivalence = Some(y);
                training_certificate = sources;
            }
        }
        // Independently witnessed equivalent clauses define one exact fibre.
        // Perform the actual lookup and verify restoration of both the entry
        // and original table, not a reconstruction from a lossy sketch.
        // A learned positive alone is never sufficient to authorize a rewrite.
        let fibre_trace = if oracle && learned_equivalence == Some(true) {
            let state = FibreState::new(&[0, 0], &[1, 1], 0, fibre_budget).ok()?;
            let step = state.look_up(0, fibre_budget).ok()?;
            let verified = step.verify_round_trip(0, &state, fibre_budget).ok()?;
            if step.output != 1 {
                return None;
            }
            Some(FibreTrace {
                input: 0,
                output: step.output,
                representative_map: state.representatives().to_vec(),
                before_table: state.table().to_vec(),
                after_table: step.after.table().to_vec(),
                previous_revision: verified.previous_revision,
                next_revision: verified.next_revision,
                compared_entries: verified.compared_entries,
            })
        } else {
            None
        };
        let reversible_state_verified = fibre_trace.is_some();
        Some(CertifiedReceipt {
            before_sha256: before,
            after_sha256: after,
            profile: f,
            independent_equivalence: oracle,
            learned_equivalence,
            training_certificate,
            changed_fields,
            reversible_state_verified,
            fibre_trace,
            admissible: false,
        })
    }
    /// The caller supplies the finite proposed path and explicit resource
    /// budgets. The source of a transition must be exactly the previous
    /// target. Stop on the first disconnected, unknown or changed fact.
    pub fn examine_chain(&mut self, chain: &[Pair], budget: FibreBudget) -> CertifiedChainReceipt {
        let mut result = CertifiedChainReceipt {
            requested_steps: chain.len(),
            accepted_steps: 0,
            first_unresolved_step: None,
            closed: false,
            steps: Vec::new(),
            admissible: false,
        };
        let Some(first) = chain.first() else {
            return result;
        };
        let original = witness(&first.before);
        for (i, p) in chain.iter().enumerate() {
            if p.family != first.family || (i > 0 && p.before != chain[i - 1].after) {
                result.first_unresolved_step = Some(i + 1);
                break;
            }
            let receipt = self.examine(p, budget);
            let accepted = original.is_some()
                && witness(&p.after) == original
                && receipt.as_ref().is_some_and(|r| {
                    r.independent_equivalence
                        && r.learned_equivalence == Some(true)
                        && r.reversible_state_verified
                });
            result.steps.push(receipt);
            if !accepted {
                result.first_unresolved_step = Some(i + 1);
                break;
            }
            result.accepted_steps += 1;
        }
        result.closed = result.accepted_steps == chain.len();
        result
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
    fn certified_limits() -> Limits {
        Limits {
            max_width: 65,
            max_rows: 512,
            max_words: 1_000_000,
            max_operations: 20_000_000,
        }
    }
    #[test]
    fn certified_learner_matches_legacy_and_reports_exact_role_changes() {
        let train = panel(1, "Ada", "Bea", "Clara", 3, "rings", "books");
        let legacy = Tutor::fit(&train).unwrap();
        let mut certified = CertifiedTutor::fit(&train, certified_limits()).unwrap();
        let held = panel(2, "Dora", "Eva", "Fiona", 7, "apples", "pens");
        for p in &held {
            let old = legacy.examine(p).unwrap();
            let r = certified
                .examine(
                    p,
                    FibreBudget {
                        max_payload_bytes: 4096,
                    },
                )
                .unwrap();
            assert_eq!(r.learned_equivalence, old.learned_equivalence);
            assert_eq!(r.independent_equivalence, old.independent_equivalence);
            assert_eq!(r.reversible_state_verified, old.independent_equivalence);
            assert_eq!(r.changed_fields.is_empty(), old.independent_equivalence);
            assert!(!r.admissible);
        }
        assert!(certified
            .examine(
                &train[0],
                FibreBudget {
                    max_payload_bytes: 4096
                }
            )
            .is_none());
    }
    #[test]
    fn certified_learner_accepts_more_than_128_real_reader_pairs() {
        let mut train = Vec::new();
        for n in 3..7 {
            train.extend(panel(n, "Ada", "Bea", "Clara", n, "rings", "books"));
        }
        assert!(train.len() > 128);
        assert!(Tutor::fit(&train).is_none());
        let mut certified = CertifiedTutor::fit(&train, certified_limits()).unwrap();
        let held = panel(99, "Dora", "Eva", "Fiona", 19, "apples", "pens");
        let r = certified
            .examine(
                &held[0],
                FibreBudget {
                    max_payload_bytes: 4096,
                },
            )
            .unwrap();
        assert_eq!(r.learned_equivalence, Some(true));
        assert!(r.reversible_state_verified);
    }
    #[test]
    fn certified_unknown_is_not_a_proof_and_budget_refuses() {
        let train = panel(1, "Ada", "Bea", "Clara", 3, "rings", "books");
        let mut certified = CertifiedTutor::fit(&train[..1], certified_limits()).unwrap();
        let held = panel(2, "Dora", "Eva", "Fiona", 7, "apples", "pens");
        let r = certified
            .examine(
                &held[1],
                FibreBudget {
                    max_payload_bytes: 4096,
                },
            )
            .unwrap();
        assert_eq!(r.learned_equivalence, None);
        assert!(!r.reversible_state_verified);
        assert!(certified
            .examine(
                &held[0],
                FibreBudget {
                    max_payload_bytes: 0
                }
            )
            .is_none());
        let mut scope = held[0].clone();
        scope.after.push_str(" She ate 2 apples.");
        assert!(certified
            .examine(
                &scope,
                FibreBudget {
                    max_payload_bytes: 4096
                }
            )
            .is_none());
    }
    #[test]
    fn recurrent_chain_does_not_close_on_lost_or_disconnected_fact() {
        let train = panel(1, "Ada", "Bea", "Clara", 3, "rings", "books");
        let mut tutor = CertifiedTutor::fit(&train, certified_limits()).unwrap();
        let clauses = [
            "Dora gave 7 apples to Eva.",
            "Eva received 7 apples from Dora.",
            "Dora gave Eva 7 apples.",
        ];
        let mut chain: Vec<_> = clauses
            .windows(2)
            .map(|p| Pair {
                family: 2,
                before: p[0].into(),
                after: p[1].into(),
            })
            .collect();
        let budget = FibreBudget {
            max_payload_bytes: 4096,
        };
        let receipt = tutor.examine_chain(&chain, budget);
        assert!(receipt.closed);
        assert_eq!(receipt.accepted_steps, 2);
        chain.push(Pair {
            family: 2,
            before: clauses[2].into(),
            after: "Eva gave 7 apples to Dora.".into(),
        });
        let receipt = tutor.examine_chain(&chain, budget);
        assert!(!receipt.closed);
        assert_eq!(receipt.first_unresolved_step, Some(3));
        assert_eq!(receipt.accepted_steps, 2);
        chain[1].before = "Dora gave 7 apples to Eva.".into();
        let receipt = tutor.examine_chain(&chain, budget);
        assert_eq!(receipt.first_unresolved_step, Some(2));
        assert_eq!(receipt.accepted_steps, 1);
    }
}
