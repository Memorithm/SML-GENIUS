//! Optional V4 policy. Every pass consumes text alone. Preserve the exact
//! parent (including its evidence and program) when nothing new is proved.
use super::super::ground;
use super::super::{ir, units::Unit};
use super::{localized, text, Answer, Digest, Hit, PlanBank, Reading, BUDGET, N};
use serde::{Deserialize, Serialize};
#[path = "constraints/ledger.rs"]
mod ledger;
#[path = "constraints/measure.rs"]
mod measure;
#[path = "constraints/rates.rs"]
mod rates;
#[path = "constraints/time.rs"]
mod time;
#[path = "constraints/witness.rs"]
pub(super) mod witness;
#[path = "constraints/wording.rs"]
mod wording;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Time,
    Measure,
    Ledger,
    Rates,
    All,
    Wording,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Policy {
    mode: Mode,
    parent: String,
}

impl PlanBank {
    /// Derive an opt-in candidate without fitting on a new question or changing
    /// any of the parent's skill counts. The serialized parent stays usable.
    pub fn with_constraints(mut self, mode: &str) -> Result<Self, &'static str> {
        if self.version != "SMLPLAN03" || self.constraint.is_some() {
            return Err("expected V3 parent");
        }
        let mode = match mode {
            "time" => Mode::Time,
            "measure" => Mode::Measure,
            "ledger" => Mode::Ledger,
            "rates" => Mode::Rates,
            "all" => Mode::All,
            "wording" => Mode::Wording,
            _ => return Err("expected time, measure, ledger, rates, all or wording"),
        };
        let parent = Digest::of(&self.encode().ok_or("oversized parent")?).to_hex();
        self.version = "SMLPLAN04".into();
        self.constraint = Some(Policy { mode, parent });
        self.encode().ok_or("oversized policy")?;
        Ok(self)
    }
    pub(super) fn valid_policy(&mut self) -> bool {
        let Some(policy) = self.constraint.take() else {
            return self.version != "SMLPLAN04";
        };
        if self.version != "SMLPLAN04" {
            return false;
        }
        self.version = "SMLPLAN03".into();
        let same = self
            .encode()
            .is_some_and(|b| Digest::of(&b).to_hex() == policy.parent);
        self.version = "SMLPLAN04".into();
        self.constraint = Some(policy);
        same
    }
}

struct Proof {
    value: N,
    op: &'static str,
    trace: String,
}
impl Proof {
    fn new(value: N, op: &'static str, trace: impl Into<String>) -> Option<Self> {
        if !value.whole() || value < N::ZERO || value > N::int(999_999) {
            return None;
        }
        Some(Self {
            value,
            op,
            trace: trace.into(),
        })
    }
}
fn has(s: &str, terms: &[&str]) -> bool {
    s.split_whitespace().any(|w| terms.contains(&w))
}
fn phrase(s: &str, terms: &[&str]) -> bool {
    terms.iter().any(|x| s.contains(x))
}
fn words(s: &str) -> String {
    text::tokenize(s)
        .into_iter()
        .map(|t| t.lower)
        .collect::<Vec<_>>()
        .join(" ")
}
struct Problem<'a> {
    q: &'a str,
    p: &'a str,
    query: String,
    body: String,
    fr: bool,
    spans: Vec<(usize, usize)>,
    hits: Vec<Hit>,
}
impl<'a> Problem<'a> {
    fn parse(input: &Reading<'a>) -> Option<Self> {
        let (q, p) = input.sources();
        if p.len() > BUDGET
            || q.len() > 2048
            || q.trim().is_empty()
            || p.trim().is_empty()
            || q.chars().chain(p.chars()).any(char::is_control)
        {
            return None;
        }
        let target = input.question_tokens();
        if target.len() < 4
            || super::super::scores::request(target)
            || super::super::super::mentions::intent(target).is_some()
        {
            return None;
        }
        let query = input.question_words().to_owned();
        if has(
            &query,
            &[
                "or",
                "ou",
                "not",
                "pas",
                "either",
                "maybe",
                "approximately",
                "roughly",
                "about",
                "environ",
                "except",
                "sauf",
                "calculate",
                "convert",
                "solve",
                "convertir",
                "convertis",
                "calcule",
            ],
        ) {
            return None;
        }
        let body = input.passage_words().to_owned();
        if has(
            &body,
            &[
                "about", "roughly", "nearly", "almost", "around", "neither", "without", "except",
                "sauf",
            ],
        ) {
            return None;
        }
        let spans = input.spans();
        if !(1..=12).contains(&spans.len()) {
            return None;
        }
        let fr = localized(&query);
        let parsed = input.numbers(fr)?;
        if !(2..=12).contains(&parsed.hits.len()) || parsed.hits.iter().any(|h| h.n <= N::ZERO) {
            return None;
        }
        // The shared scan keeps sentence-local offsets. Only this owned
        // copy needs absolute passage positions for typed IR literals.
        let mut hits = parsed.hits.clone();
        for h in &mut hits {
            if let Some(i) = h.sid {
                let l = spans[i].0;
                h.range = (l + h.range.start)..(l + h.range.end);
            }
        }
        // Ground the container noun even when "full" intervenes.
        let supported = if target.len() >= 4
            && target[0].lower == "how"
            && target[1].lower == "many"
            && matches!(target[2].lower.as_str(), "full" | "whole" | "complete")
        {
            let mut adjusted = target.to_vec();
            adjusted.remove(2);
            ground::supported(&adjusted, p, &hits, spans, input.passage_tokens())
        } else {
            parsed.supported
        };
        // In "two $20 bills" the same currency sign touches both
        // magnitudes. Neither token is an independent cash flow.
        if hits.windows(2).any(|pair| {
            let [a, b] = pair else { return false };
            if a.sid != b.sid {
                return false;
            }
            let src = if a.sid.is_some() { p } else { q };
            matches!(
                src[a.range.end..b.range.start].trim(),
                "$" | "€" | "£" | "¢"
            )
        }) || !supported
        {
            return None;
        }
        Some(Self {
            q,
            p,
            query,
            body,
            spans: spans.to_vec(),
            hits,
            fr,
        })
    }

    fn solve(&self, mode: Mode, fallback: impl FnOnce() -> Option<Proof>) -> Option<Proof> {
        let mut chosen = None;
        for (kind, solver) in [
            (Mode::Time, time::solve as fn(&Problem<'_>) -> Option<Proof>),
            (Mode::Measure, measure::solve),
            (Mode::Ledger, ledger::solve),
            (Mode::Rates, rates::solve),
        ] {
            if !matches!(mode, Mode::All | Mode::Wording) && mode != kind {
                continue;
            }
            if let Some(found) = solver(self) {
                if chosen.is_some() {
                    return None;
                }
                chosen = Some(found);
            }
        }
        // A disagreement above is final. A wording pass is only allowed
        // after every original solver abstained.
        if chosen.is_none() && mode == Mode::Wording {
            chosen = wording::solve(self);
        }
        chosen.or_else(fallback)
    }
}
impl Policy {
    pub(super) fn predict(
        &self,
        input: &Reading,
        old: Option<&Answer>,
        witness: Option<&witness::Policy>,
    ) -> Option<(Answer, String)> {
        // The legacy distance/time operator accepts both distances and
        // speeds as numerators. Only V5 may reinterpret it, and only when
        // every leg explicitly names a rate and its elapsed time.
        let legacy_mean = witness.is_some() && old.is_some_and(|a| a.operator == "mean_speed");
        if !legacy_mean
            && old.is_some_and(|a| {
                !matches!(
                    a.operator,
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
                        | "duration"
                        | "mean"
                        | "product_share"
                )
            })
        {
            return None;
        }
        let problem = Problem::parse(input)?;
        let next = || witness?.solve(&problem, input);
        let proof = if legacy_mean {
            next().filter(|v| v.op == "time_weighted_speed")?
        } else {
            problem.solve(self.mode, next)?
        };
        let text = proof.value.render();
        if old.is_some_and(|a| a.text == text) {
            return None;
        }
        Some((
            Answer {
                text,
                operator: proof.op,
                evidence: (0..problem.spans.len()).collect(),
            },
            proof.trace,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn solve(q: &str, p: &str) -> Option<(&'static str, N)> {
        let r = Problem::parse(&Reading::new(q, p))?.solve(Mode::All, || None)?;
        Some((r.op, r.value))
    }
    #[test]
    fn ages_share_a_clock_unless_the_text_sets_two_dates() {
        assert_eq!(
            solve(
                "Quel âge avait Léa il y a 4 ans ?",
                "Noé a 13 ans. Léa a 5 ans de plus que Noé."
            ),
            Some(("age_at_date", N::int(14)))
        );
        assert_eq!(
            solve(
                "How many years older is Sol than Dev?",
                "Dev is 3 years older than Sol. Sol is 11 years old."
            ),
            None
        );
        assert_eq!(
            solve(
                "How old is Dev now?",
                "In 4 years, Dev will be twice as old as Sol. Sol is 11 years old."
            ),
            Some(("age_at_date", N::int(26)))
        );
        assert_eq!(
            solve(
                "How old is Dev now?",
                "In 4 years, Dev will be twice as old as Sol is now. Sol is 11 years old."
            ),
            Some(("age_at_date", N::int(18)))
        );
        assert_eq!(
            solve(
                "How old is Dev now?",
                "Dev is 3 years older than Sol. Together they are 35 years old."
            ),
            Some(("age_at_date", N::int(19)))
        );
        assert_eq!(
            solve(
                "How old is Dev now?",
                "Dev is 3 years older than Sol. Together they are 34 years old."
            ),
            None
        );
        assert_eq!(
            solve(
                "How old is Dev now?",
                "Dev is 3 years older than Sol. Sol is 11 years old. Dev is 16 years old."
            ),
            None
        );
        assert_eq!(
            solve(
                "Quel âge aura Luc dans 2 ans ?",
                "Paul a 12 ans. Luc a 3 ans de plus que Paul."
            ),
            Some(("age_at_date", N::int(17)))
        );
        assert_eq!(
            solve(
                "In how many years will Mia be 35 years old?",
                "Mia is 12 years old. Tom is 3 years older than Mia."
            ),
            Some(("years_to_age", N::int(23)))
        );
        assert_eq!(
            solve(
                "How old is Dev now?",
                "Dev is 3 years older than Sol. Sol is 4 years younger than Dev."
            ),
            None
        );
        assert_eq!(
            solve(
                "How old is Dev now?",
                "Dev is 3 years older than Sol. Sol is 3 years younger than Dev."
            ),
            None
        );
        assert_eq!(
            solve(
                "How old is Dev now?",
                "Dev is 13 years old. Sol is 4 years younger than Dev."
            ),
            Some(("age_at_date", N::int(13)))
        );
        assert_eq!(
            solve(
                "How old is Dev now?",
                "Dev is 3 years older than Sol. Sol is 11 years old."
            ),
            Some(("age_at_date", N::int(14)))
        );
        assert_eq!(
            solve(
                "How old was Dev 19 years ago?",
                "Dev is 3 years older than Sol. Sol is 11 years old."
            ),
            None
        );
    }
    #[test]
    fn typed_units_bind_supply_and_direction_even_after_utf8() {
        assert_eq!(
            solve(
                "How many meters farther did Mia run on Friday than Monday?",
                "Mia ran 3 kilometers on Friday. Mia ran 500 meters on Monday."
            ),
            Some(("typed_measure", N::int(2500)))
        );
        assert_eq!(
            solve(
                "How many more meters did Mia run than Ian?",
                "Mia ran 3 kilometers. Ian ran 500 meters."
            ),
            None
        );
        assert_eq!(
            solve(
                "How many full bottles can the shop fill?",
                "A shop has 5 liters of juice. Each bottle holds 700 milliliters."
            ),
            Some(("typed_capacity", N::int(7)))
        );
        assert_eq!(
            solve(
                "How many full bottles can the shop fill?",
                "Each bottle holds 700 milliliters. A shop has 5 liters of juice."
            ),
            Some(("typed_capacity", N::int(7)))
        );
        assert_eq!(
            solve(
                "How many full bottles can the shop fill?",
                "Each bottle holds 700 milliliters. A shop has 500 milliliters of juice."
            ),
            Some(("typed_capacity", N::int(0)))
        );
        assert_eq!(
            solve(
                "Combien de bouteilles pleines peut-elle remplir ?",
                "Éloïse a 5 litres de jus. Chaque bouteille contient 700 millilitres."
            ),
            Some(("typed_capacity", N::int(7)))
        );
        assert_eq!(
            solve(
                "How many meters farther did Mia run on Friday than Monday?",
                "Mia ran 3 kilometers on Friday. She ran 500 meters on Monday."
            ),
            Some(("typed_measure", N::int(2500)))
        );
        assert_eq!(
            solve(
                "How many meters farther did Mia run on Monday than Friday?",
                "Mia ran 3 kilometers on Friday. She ran 500 meters on Monday."
            ),
            None
        );
        assert_eq!(
            solve(
                "How many minutes did Hugo run?",
                "Hugo ran 2 kilometers. Sara ran 10 minutes."
            ),
            None
        );
    }
    #[test]
    fn match_prices_by_noun_and_reject_shared_currency_signs() {
        assert_eq!(
            solve(
                "How much does each lamp cost?",
                "Each shelf costs $8. Roy spent a total of $60 for 3 shelves and 4 lamps."
            ),
            Some(("missing_unit_price", N::int(9)))
        );
        assert_eq!(
            solve(
                "How much does each knife cost?",
                "Each spoon costs $2. Roy spent a total of $40 for 4 knives and 6 spoons."
            ),
            Some(("missing_unit_price", N::int(7)))
        );
        assert_eq!(
            solve(
                "How much money does Mia have left?",
                "Mia had $100. She spent $40 and paid $20."
            ),
            None
        );
        assert_eq!(
            solve(
                "How much did Mia spend?",
                "Mia bought 2 books at $5 each. Roy bought 4 pens at $3 each."
            ),
            None
        );
        assert_eq!(
            solve(
                "How much does each book cost?",
                "Mia paid a total of $62 for 4 books and 3 pens. Each pen costs $6."
            ),
            Some(("missing_unit_price", N::int(11)))
        );
        assert_eq!(
            solve(
                "How much did Mia spend in total?",
                "Mia bought 4 books and 3 pens. Each pen costs $6. Each book costs $11."
            ),
            Some(("transaction_balance", N::int(62)))
        );
        assert_eq!(
            solve(
                "How much did Mia spend in total?",
                "Mia bought 4 books and 3 pens. Each book costs $11. Each pen costs $6."
            ),
            Some(("transaction_balance", N::int(62)))
        );
        assert_eq!(
            solve(
                "How much profit did Mia make?",
                "Mia bought 5 books at $5 each. She sold the books for $90 in total."
            ),
            Some(("transaction_balance", N::int(65)))
        );
        assert_eq!(
            solve(
                "How much change does Mia get?",
                "Mia bought 2 books at $5 each. She had one $50 bill."
            ),
            None
        );
        assert_eq!(
            solve(
                "How much does Mia spend?",
                "Mia bought 2 books and 5 pens. Each book costs $8. Each pen costs €4."
            ),
            None
        );
        assert_eq!(
            solve(
                "How much does Mia spend?",
                "Mia bought 2 books and 5 books. Each book costs $8. Each book costs $4."
            ),
            None
        );
    }
    #[test]
    fn solve_flow_in_both_directions_and_separate_calendar_time() {
        assert_eq!(
            solve(
                "How much does Mia save in a year?",
                "Mia earns $500 per month. The expenses are $200 per month."
            ),
            Some(("net_per_period", N::int(3600)))
        );
        assert_eq!(solve("How many days does the tank need to fill up?",
            "The tank can hold 12 liters. It collects 400 milliliters and 800 milliliters every day."),
            Some(("time_to_goal",N::int(10))));
        assert_eq!(solve("How many months does Roy need to meet his goal?",
            "Roy is required to fly 160 hours. He has already completed 10 hours and 30 hours. He will fly 20 hours every month."),
            Some(("time_to_goal",N::int(6))));
        assert_eq!(
            solve(
                "To meet his goal in 6 months, how many hours per month must Roy fly?",
                "Roy is required to fly 160 hours. He has already completed 10 hours and 30 hours."
            ),
            Some(("rate_to_goal", N::int(20)))
        );
        assert_eq!(solve("How many months will it take to break even?",
            "Mia spent $1200 on a machine. She earns $500 per month. Her expenses are $200 per month."),
            Some(("break_even",N::int(4))));
        assert_eq!(
            solve(
                "How much does Mia save in a year?",
                "Mia earns $500 per month. Her expenses are $200 per month."
            ),
            Some(("net_per_period", N::int(3600)))
        );
        assert_eq!(
            solve(
                "How much does Mia save in a month?",
                "Mia earns $500 per month. Her expenses are $5 per day."
            ),
            None
        );
    }
}
