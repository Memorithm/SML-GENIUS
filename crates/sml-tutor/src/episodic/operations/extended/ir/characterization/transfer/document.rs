//! Full closed-fragment document custody alongside the reduced goal projection.
//! A matching answer is not a certificate for any internal relation. The
//! original closed transfer witness remains the independent admission boundary.
use super::{check, Certificate, Digest, Edge, Moment, Plan, Refusal, Span};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InventoryFact<'a> {
    Anchor {
        owner: &'a str,
        item: &'a str,
        moment: Edge,
        quantity: i128,
    },
    Transfer {
        giver: &'a str,
        receiver: &'a str,
        item: &'a str,
        quantity: i128,
    },
    Metadata {
        label: &'a str,
        number: i128,
    },
}

#[derive(Debug, Serialize)]
pub struct Occurrence<'a> {
    pub row: usize,
    pub source: Span,
    pub literal: &'a str,
    pub fact: InventoryFact<'a>,
    pub global_transfer_rank: Option<usize>,
}

#[derive(Debug, Serialize)]
pub struct AccountStep {
    pub row: usize,
    pub global_transfer_rank: usize,
    pub signed_quantity: i128,
    pub balance_after: Option<i128>,
}

#[derive(Debug, Serialize)]
pub struct AccountHistory<'a> {
    pub owner: &'a str,
    pub item: &'a str,
    pub anchor_row: Option<usize>,
    pub opening: Option<i128>,
    pub minimum_possible_opening: i128,
    pub steps: Vec<AccountStep>,
}

#[derive(Debug, Serialize)]
pub struct Document<'a> {
    pub schema: &'static str,
    pub question_sha256: String,
    pub passage_sha256: String,
    // These are exact input references, not reconstructed strings. Callers
    // can replay every occurrence, including unused and cancelling facts.
    pub question: &'a str,
    pub passage: &'a str,
    pub plan: Plan,
    pub goal_certificate: Certificate,
    pub reference_value: i128,
    pub replayed_goal_value: i128,
    pub occurrences: Vec<Occurrence<'a>>,
    pub histories: Vec<AccountHistory<'a>>,
    pub all_account_anchors_observed: bool,
    pub admissible: bool,
}

#[derive(Default)]
struct Account {
    anchor: Option<(usize, Edge, i128)>,
    steps: Vec<AccountStep>,
}

impl Account {
    fn history<'a>(mut self, owner: &'a str, item: &'a str) -> Result<AccountHistory<'a>, Refusal> {
        let mut delta = 0i128;
        let mut minimum = 0i128;
        for step in &self.steps {
            delta = delta
                .checked_add(step.signed_quantity)
                .ok_or(Refusal::Domain)?;
            minimum = minimum.min(delta);
        }
        let minimum_possible_opening = minimum.checked_neg().ok_or(Refusal::Domain)?;
        let opening = match self.anchor {
            Some((_, Edge::Opening, n)) => Some(n),
            Some((_, Edge::Closing, n)) => Some(n.checked_sub(delta).ok_or(Refusal::Domain)?),
            None => None,
            _ => return Err(Refusal::Proof),
        };
        if opening.is_some_and(|n| n < minimum_possible_opening) {
            return Err(Refusal::Domain);
        }
        let mut current = opening;
        for step in &mut self.steps {
            if let Some(balance) = current {
                current = Some(
                    balance
                        .checked_add(step.signed_quantity)
                        .ok_or(Refusal::Domain)?,
                );
            }
            step.balance_after = current;
        }
        Ok(AccountHistory {
            owner,
            item,
            anchor_row: self.anchor.map(|(row, _, _)| row),
            opening,
            minimum_possible_opening,
            steps: self.steps,
        })
    }
}

/// Validate the same closed fragment, then retain every source occurrence and
/// independently replay every account along global transfer ranks. Unknown
/// opening balances stay unknown, even when the requested goal is exact.
pub fn read_document<'a>(q: &'a str, p: &'a str) -> Result<Document<'a>, Refusal> {
    super::super::super::source_bounds(q, p).map_err(|_| Refusal::Source)?;
    let (plan, goal_certificate, reference_value) = check::reference_plan(q, p)?;
    let mut occurrences = Vec::new();
    let mut accounts = BTreeMap::<(&str, &str), Account>::new();
    let mut rank = 0usize;
    let at = |s: Span| p.get(s.start..s.end).ok_or(Refusal::Source);
    let mut clauses = p
        .trim()
        .strip_suffix('.')
        .ok_or(Refusal::Source)?
        .split('.');
    for (row, observation) in plan.rows.iter().enumerate() {
        let clause = clauses.next().ok_or(Refusal::Source)?;
        let source = super::witness::span(p, clause);
        let quantity: i128 = at(observation.number)?
            .parse()
            .map_err(|_| Refusal::Domain)?;
        let (fact, global_transfer_rank) = match observation.role {
            Edge::Other => {
                let label = clause.split_whitespace().next().ok_or(Refusal::Source)?;
                (
                    InventoryFact::Metadata {
                        label,
                        number: quantity,
                    },
                    None,
                )
            }
            edge @ (Edge::Opening | Edge::Closing) => {
                let owner = at(observation.actor.ok_or(Refusal::Source)?)?;
                let item = at(observation.item.ok_or(Refusal::Dimension)?)?;
                let account = accounts.entry((owner, item)).or_default();
                if account.anchor.replace((row, edge, quantity)).is_some() {
                    return Err(Refusal::Conflict);
                }
                (
                    InventoryFact::Anchor {
                        owner,
                        item,
                        moment: edge,
                        quantity,
                    },
                    None,
                )
            }
            edge @ (Edge::Outflow | Edge::Inflow) => {
                let actor = at(observation.actor.ok_or(Refusal::Source)?)?;
                let peer = at(observation.peer.ok_or(Refusal::Source)?)?;
                let item = at(observation.item.ok_or(Refusal::Dimension)?)?;
                rank = rank.checked_add(1).ok_or(Refusal::Domain)?;
                let (giver, receiver) = if edge == Edge::Outflow {
                    (actor, peer)
                } else {
                    (peer, actor)
                };
                for (owner, signed_quantity) in [(giver, -quantity), (receiver, quantity)] {
                    accounts
                        .entry((owner, item))
                        .or_default()
                        .steps
                        .push(AccountStep {
                            row,
                            global_transfer_rank: rank,
                            signed_quantity,
                            balance_after: None,
                        });
                }
                (
                    InventoryFact::Transfer {
                        giver,
                        receiver,
                        item,
                        quantity,
                    },
                    Some(rank),
                )
            }
        };
        occurrences.push(Occurrence {
            row,
            source,
            literal: clause,
            fact,
            global_transfer_rank,
        });
    }
    if clauses.next().is_some() {
        return Err(Refusal::Source);
    }
    let histories = accounts
        .into_iter()
        .map(|((owner, item), account)| account.history(owner, item))
        .collect::<Result<Vec<_>, _>>()?;
    let unobserved = histories.iter().filter(|h| h.opening.is_none()).count();
    if unobserved != goal_certificate.unobserved_accounts {
        return Err(Refusal::Proof);
    }

    // Independently read the requested time cut from the retained account
    // histories, not from the reduced occurrence polynomial. This verifies
    // that the new replay agrees with the existing reference on its actual
    // target without pretending the two share no parser.
    let cut = match plan.goal.moment {
        Moment::Initial => 0,
        Moment::Now => rank,
        Moment::After(n) => n,
    };
    let item = &q[plan.goal.item.start..plan.goal.item.end];
    let mut replayed_goal_value = 0i128;
    for owner in &plan.goal.owners {
        let owner = &q[owner.start..owner.end];
        let h = histories
            .iter()
            .find(|h| h.owner == owner && h.item == item)
            .ok_or(Refusal::Missing)?;
        let value = match h.steps.iter().rev().find(|s| s.global_transfer_rank <= cut) {
            Some(s) => s.balance_after,
            None => h.opening,
        }
        .ok_or(Refusal::Proof)?;
        replayed_goal_value = replayed_goal_value
            .checked_add(value)
            .ok_or(Refusal::Domain)?;
    }
    if replayed_goal_value != reference_value {
        return Err(Refusal::Proof);
    }
    Ok(Document {
        schema: "sml-closed-transfer-document/v1",
        question_sha256: Digest::of(q.as_bytes()).to_hex(),
        passage_sha256: Digest::of(p.as_bytes()).to_hex(),
        question: q,
        passage: p,
        plan,
        goal_certificate,
        reference_value,
        replayed_goal_value,
        occurrences,
        histories,
        all_account_anchors_observed: unobserved == 0,
        admissible: false,
    })
}

#[derive(Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Relation {
    DifferentInventory,
    InventoryEquivalentOnly,
    SameClosedFacts,
}

#[derive(Debug, Serialize)]
pub struct Comparison {
    pub relation: Relation,
    pub source_bytes_equal: bool,
    pub same_numeric_answer: bool,
    pub same_goal: bool,
    pub same_goal_projection: bool,
    pub first_inventory_difference: Option<usize>,
    pub first_lexical_difference: Option<usize>,
    pub both_all_account_anchors_observed: bool,
    pub semantic_equivalence_certified: bool,
    pub admissible: bool,
}

fn goal_key<'a>(d: &Document<'a>) -> (Vec<&'a str>, &'a str, Moment) {
    let q = d.question;
    let g = &d.plan.goal;
    (
        g.owners.iter().map(|s| &q[s.start..s.end]).collect(),
        &q[g.item.start..g.item.end],
        g.moment,
    )
}

/// Compare independently reconstructed full documents, never a learned or
/// caller-supplied receipt. Preserve global event order. A verb change or
/// different perspective can preserve inventory but has no general semantic
/// equivalence certificate; the source grammar does not encode commercial
/// intent, modality, causal context, or general natural-language semantics.
pub fn compare_documents(
    before_q: &str,
    before_p: &str,
    after_q: &str,
    after_p: &str,
) -> Result<Comparison, Refusal> {
    let a = read_document(before_q, before_p)?;
    let b = read_document(after_q, after_p)?;
    let first_diff = |equal: &dyn Fn(&Occurrence<'_>, &Occurrence<'_>) -> bool| {
        a.occurrences
            .iter()
            .zip(&b.occurrences)
            .position(|(x, y)| !equal(x, y))
            .or_else(|| {
                (a.occurrences.len() != b.occurrences.len())
                    .then_some(a.occurrences.len().min(b.occurrences.len()))
            })
    };
    let first_inventory_difference =
        first_diff(&|x, y| x.fact == y.fact && x.global_transfer_rank == y.global_transfer_rank);
    let first_lexical_difference = first_diff(&|x, y| {
        x.literal
            .split_whitespace()
            .eq(y.literal.split_whitespace())
    });
    let same_goal = goal_key(&a) == goal_key(&b);
    // Compare the symbolic occurrence projection, not the reference value.
    // Conservative row-index alignment: do not infer a mapping after moving
    // or deleting facts, even if the remaining numbers happen to agree.
    let support_equal = a.goal_certificate.support == b.goal_certificate.support
        && a.goal_certificate.support.iter().all(|&row| {
            a.plan.coefficients[row] == b.plan.coefficients[row]
                && a.occurrences[row].fact == b.occurrences[row].fact
                && a.occurrences[row]
                    .literal
                    .split_whitespace()
                    .eq(b.occurrences[row].literal.split_whitespace())
        });
    Ok(Comparison {
        relation: if first_inventory_difference.is_some() {
            Relation::DifferentInventory
        } else if first_lexical_difference.is_some() || !same_goal {
            Relation::InventoryEquivalentOnly
        } else {
            Relation::SameClosedFacts
        },
        source_bytes_equal: before_q == after_q && before_p == after_p,
        same_numeric_answer: a.reference_value == b.reference_value,
        same_goal,
        same_goal_projection: same_goal && support_equal,
        first_inventory_difference,
        first_lexical_difference,
        both_all_account_anchors_observed: a.all_account_anchors_observed
            && b.all_account_anchors_observed,
        semantic_equivalence_certified: false,
        admissible: false,
    })
}
