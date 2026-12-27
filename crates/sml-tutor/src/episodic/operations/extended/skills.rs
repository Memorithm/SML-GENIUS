//! Optional task-specific numeric memory. Only the admission of a skill
//! is learned. No problem text, value, answer or lookup table is used at
//! inference. Fingerprints are consulted only for fit and split checks.
use super::{localized, text, Answer, Digest, Hit, PlanBank, Reading, BUDGET, CAP, N};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[path = "skills/conversion.rs"]
mod conversion;
#[path = "skills/flows.rs"]
mod flows;
#[path = "skills/graph.rs"]
mod graph;
#[path = "skills/ownership.rs"]
mod ownership;
#[path = "skills/parallel.rs"]
mod parallel;
#[path = "skills/shares.rs"]
mod shares;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub(super) enum Task {
    Perimeter,
    Parallel,
    Owners,
    Parts,
    Comparison,
    Chain,
    Inventory,
    Shortfall,
    UnitPrice,
    Periods,
    Batches,
    Change,
    Percent,
    Remainder,
    Growth,
    InverseShare,
    AdjustedPrice,
    Capacity,
    Calendar,
    Bundles,
    PriceRatio,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Evidence {
    seen: usize,
    exact: usize,
}
impl Evidence {
    // A training-frequency screen, not an estimate of held-out accuracy.
    fn ready(&self) -> bool {
        self.exact >= 2 && self.exact * 3 >= self.seen * 2
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Memory {
    tasks: BTreeMap<Task, Evidence>,
    seen: Vec<String>,
    parent: String,
}

fn identity(q: &str, p: &str) -> String {
    Digest::of(format!("{q}\t{p}").as_bytes()).to_hex()
}

impl Memory {
    pub(super) fn overlaps(&self, data: &str) -> bool {
        data.lines().take(CAP + 1).any(|line| {
            let mut fields = line.split('\t');
            let (Some(q), Some(p)) = (fields.next(), fields.next()) else {
                return true;
            };
            q.len() > 2048 || p.len() > 16384 || self.seen.binary_search(&identity(q, p)).is_ok()
        })
    }

    pub(super) fn valid(&self, bank: &PlanBank) -> bool {
        let n = self.seen.len();
        n > 0
            && n <= CAP
            && !self.tasks.is_empty()
            && self.parent == bank.base_pin()
            && self.seen.windows(2).all(|w| w[0] < w[1])
            && self
                .seen
                .iter()
                .all(|s| Digest::from_hex(s).is_some_and(|p| p != Digest::ZERO && p.to_hex() == *s))
            && self
                .tasks
                .values()
                .all(|e| e.seen > 0 && e.exact <= e.seen && e.seen <= n)
            && self.tasks.values().map(|e| e.seen).sum::<usize>() <= n
    }

    pub(super) fn predict(
        &self,
        input: &Reading,
        previous: Option<&Answer>,
    ) -> Option<(Answer, String)> {
        let (proof, evidence) = solve_reading(input)?;
        if !self.tasks.get(&proof.task)?.ready() {
            return None;
        }
        let value = proof.value.render();
        if let Some(old) = previous {
            if old.text == value
                // Local word order alone cannot identify the requested group
                // reliably. Use this proposal only when the parent abstains.
                || proof.task == Task::Parts
                || !matches!(
                    old.operator,
                    "inferred_program"
                        | "relational_program"
                        | "balance"
                        | "sum"
                        | "share"
                        | "nested_shares"
                        | "split_sum"
                        | "product_chain"
                        | "product"
                        | "relative"
                        | "proportion"
                        | "relative_total"
                        | "absolute_gap"
                        | "gap_products"
                        | "sum_products"
                        | "compound_percentage"
                        | "decrease"
                        | "increase"
                )
            {
                return None;
            }
        }
        Some((
            Answer {
                text: value,
                operator: proof.name,
                evidence,
            },
            proof.program,
        ))
    }
}

impl PlanBank {
    // The parent serialization excludes memory. V1 and V2 images remain
    // byte-identical and are not rewritten when another skill is learned.
    fn base_pin(&self) -> String {
        #[derive(Serialize)]
        struct Core<'a> {
            version: &'static str,
            training: &'a str,
            rows: &'a [super::Support],
            #[serde(skip_serializing_if = "Option::is_none")]
            ranker: Option<&'a super::relations::Ranker>,
        }
        let base = Core {
            version: if self.ranker.is_some() {
                "SMLPLAN02"
            } else {
                "SMLPLAN01"
            },
            training: &self.training,
            rows: &self.rows,
            ranker: self.ranker.as_ref(),
        };
        Digest::of(&serde_json::to_vec(&base).expect("serializable bank")).to_hex()
    }

    /// Build a separate immutable candidate. Repeated inputs, even with a
    /// different label, cannot be used to manufacture additional support.
    /// Existing admitted tasks are sealed. Evaluate before any adoption.
    pub fn fit_skills(&self, data: &str) -> Result<Self, &'static str> {
        if self.constraint.is_some() {
            return Err("extend the unmodified skill parent first");
        }
        let bytes = self.encode().ok_or("parent size")?;
        let mut next = Self::decode(&bytes, Digest::of(&bytes)).ok_or("parent image")?;
        let mut memory = next.skills.take().unwrap_or_else(|| Memory {
            parent: self.base_pin(),
            ..Memory::default()
        });
        let mut ids: BTreeSet<_> = memory.seen.into_iter().collect();
        let mut additions = BTreeMap::<Task, Evidence>::new();
        for line in data.lines() {
            let (q, p, y) = super::super::super::row(line)?;
            if ids.len() >= CAP || !admissible(q, p) || y > 999_999 || !ids.insert(identity(q, p)) {
                return Err("invalid or duplicate skill observation");
            }
            if let Some((proof, _)) = solve(q, p) {
                if memory.tasks.get(&proof.task).is_some_and(Evidence::ready) {
                    continue;
                }
                let votes = additions.entry(proof.task).or_default();
                votes.seen += 1;
                votes.exact += usize::from(proof.value == N::int(y.into()));
            }
        }
        if additions.is_empty() {
            return Err("no new skill observations");
        }
        for (task, more) in additions {
            let votes = memory.tasks.entry(task).or_default();
            votes.seen += more.seen;
            votes.exact += more.exact;
        }
        memory.seen = ids.into_iter().collect();
        next.version = "SMLPLAN03".into();
        next.skills = Some(memory);
        next.encode().ok_or("oversized candidate")?;
        Ok(next)
    }
}

fn admissible(q: &str, p: &str) -> bool {
    q.len() <= 2048
        && p.len() <= 16384
        && !q.trim().is_empty()
        && !p.trim().is_empty()
        && !q.chars().chain(p.chars()).any(char::is_control)
}
fn has(s: &str, terms: &[&str]) -> bool {
    s.split_whitespace().any(|w| terms.contains(&w))
}
fn words(s: &str) -> String {
    text::tokenize(s)
        .into_iter()
        .map(|w| w.lower)
        .collect::<Vec<_>>()
        .join(" ")
}
fn sum(v: &[Hit]) -> Option<N> {
    v.iter().try_fold(N::ZERO, |z, h| z.add(h.n))
}

/// A proposed integer must reconstruct the original observations, within
/// the domain of the task. This checks arithmetic, not semantic uniqueness.
struct Proof {
    task: Task,
    name: &'static str,
    value: N,
    program: String,
}
impl Proof {
    fn check(
        task: Task,
        name: &'static str,
        value: N,
        program: impl Into<String>,
        residual: impl FnOnce(N) -> Option<N>,
    ) -> Option<Self> {
        if !value.whole()
            || value < N::ZERO
            || value > N::int(999_999)
            || residual(value)? != N::ZERO
        {
            return None;
        }
        Some(Self {
            task,
            name,
            value,
            program: program.into(),
        })
    }
}

fn solve(q: &str, p: &str) -> Option<(Proof, Vec<usize>)> {
    solve_reading(&Reading::new(q, p))
}
fn solve_reading(input: &Reading) -> Option<(Proof, Vec<usize>)> {
    let (q, p) = input.sources();
    if !admissible(q, p) {
        return None;
    }
    let query = input.question_tokens();
    let question = input.question_words();
    let passage = input.passage_words();
    if query.len() < 4
        || super::super::scores::request(query)
        || has(
            question,
            &[
                "convert",
                "convertir",
                "calculate",
                "calcule",
                "solve",
                "or",
                "ou",
                "approximately",
                "environ",
                "either",
                "maybe",
                "except",
                "sauf",
                "not",
                "pas",
            ],
        )
        || has(
            passage,
            &[
                "approximately",
                "nearly",
                "about",
                "around",
                "roughly",
                "almost",
                "either",
                "neither",
                "without",
                "except",
                "sauf",
                "environ",
            ],
        )
    {
        return None;
    }
    let fr = localized(question);
    let spans = input.spans();
    let parsed = input.numbers(fr)?;
    let hits = &parsed.hits;
    if !(2..=12).contains(&hits.len())
        || !parsed.supported
        || hits.iter().any(|x| x.n <= N::ZERO)
        || spans.iter().map(|(i, j)| j - i).sum::<usize>() > BUDGET
    {
        return None;
    }
    let currencies = hits
        .iter()
        .filter_map(|h| h.unit)
        .filter(|u| u.money())
        .map(|u| u.kind)
        .chain(
            query
                .iter()
                .filter_map(|t| super::super::units::Unit::from(&t.lower))
                .filter(|u| u.money())
                .map(|u| u.kind),
        )
        .collect::<BTreeSet<_>>();
    if currencies.len() > 1 {
        return None;
    }
    if let Some(proof) = graph::solve(question, p, hits) {
        return Some((proof, (0..spans.len()).collect()));
    }
    if super::super::super::mentions::intent(query).is_some() {
        return None;
    }
    if let Some(proof) = parallel::integrated(question, passage, hits) {
        return Some((proof, (0..spans.len()).collect()));
    }
    if let Some(proof) = conversion::solve(question, passage, hits) {
        return Some((proof, (0..spans.len()).collect()));
    }
    let mut proof = None;
    for solver in [ownership::solve, flows::solve, shares::solve] {
        if let Some(candidate) = solver(question, passage, hits) {
            if proof.is_some() {
                return None;
            }
            proof = Some(candidate);
        }
    }
    Some((proof?, (0..spans.len()).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lessons_are_grounded_and_exact() {
        let mut families = BTreeSet::new();
        for row in include_str!("../../../../tests/data/numeric-skills.tsv").lines() {
            let (q, p, y) = super::super::super::super::row(row).unwrap();
            let (proof, refs) = solve(q, p).unwrap_or_else(|| panic!("{p}"));
            assert_eq!(proof.value, N::int(y.into()), "{q}");
            assert_eq!(refs.len(), text::sentences(p).len());
            families.insert(proof.task);
        }
        assert!(families.len() >= 12);
    }

    #[test]
    fn inverse_check_rejects_perturbed_answers_and_non_integers() {
        for n in 1..=64 {
            for delta in [-1, 0, 1] {
                let result = Proof::check(
                    Task::Capacity,
                    "test",
                    N::int(n + delta),
                    "capacity/size",
                    |x| x.mul(N::int(7))?.sub(N::int(7 * n)),
                );
                assert_eq!(result.is_some(), delta == 0);
            }
        }
        assert!(
            Proof::check(Task::Capacity, "test", N::new(1, 2).unwrap(), "", |_| Some(
                N::ZERO
            ))
            .is_none()
        );
    }

    #[test]
    fn partition_fallback_never_overrides_a_parent() {
        let q = "How many pears did the shop sell?";
        let p = "The shop sold 3 times as many apples as pears. It sold 48 fruits in total.";
        let mut memory = Memory::default();
        memory
            .tasks
            .insert(Task::Parts, Evidence { seen: 3, exact: 3 });
        assert_eq!(
            memory.predict(&Reading::new(q, p), None).unwrap().0.text,
            "12"
        );
        for n in 0..=96 {
            let old = Answer {
                text: n.to_string(),
                operator: "balance",
                evidence: vec![0],
            };
            assert!(memory.predict(&Reading::new(q, p), Some(&old)).is_none());
        }
    }

    #[test]
    fn named_constraints_recover_direct_inverse_and_aggregate_values() {
        for n in 2..=33 {
            let text=format!("Ada has {n} cards. Bea has 4 more cards than Ada. Cora has twice as many cards as Bea.");
            let rev=format!("Cora has {} cards. Bea has 4 more cards than Ada. Cora has twice as many cards as Bea.",2*(n+4));
            let total = format!(
                "Together Ada and Bea have {} cards. Bea has 4 more cards than Ada.",
                2 * n + 4
            );
            for (p, q, y) in [
                (&text, "How many cards does Cora have?", 2 * (n + 4)),
                (&text, "How many cards do they have together?", 4 * n + 12),
                (&rev, "How many cards does Ada have?", n),
                (&total, "How many cards does Ada have?", n),
                (&total, "How many cards does Bea have?", n + 4),
            ] {
                let (proof, _) = solve(q, p).unwrap_or_else(|| panic!("{p} {q}"));
                assert_eq!(proof.task, Task::Owners);
                assert_eq!(proof.value, N::int(y));
            }
        }
    }

    #[test]
    fn unsupported_inputs_are_not_reinterpreted_as_verified() {
        for (p,q) in [
            ("Ada has 6 cards. Bea has twice as many cards as Ada.","How many cards does Lia have?"),
            ("Ira has 23 beads. Kim gave 8 beads to Lou.","How many beads does Ira have now?"),
            ("The tank contains 3 liters. Each bottle holds 5 grams.","How many bottles can we fill?"),
            ("I paid $24 for 3 boxes. Each box costs 2 euros.","What was the price per box?"),
            ("A pump delivers 6 liters per hour. A car moves 7 miles per hour.","How many liters in total after 3 hours?"),
            ("Zoé a 12 cartes. Elle donne 3 cartes ou 4 cartes.","Combien de cartes garde Zoé maintenant ?"),
            ("The class meets 30 minutes per day for 2 months.","How many hours does the class last?"),
            ("Ada has 6 cards. Bea has twice as many cards as Ada. Ada has twice as many cards as Bea.","How many cards does Bea have?"),
            ("The box has 18 tokens. I removed 24 tokens.","How many tokens do I have left?"),
            ("I have 3 jars. Each jar contains 6 coins.","How many cars remain in the lot?"),
        ]{assert!(solve(q,p).is_none(),"{p} {q}")}
    }
}
