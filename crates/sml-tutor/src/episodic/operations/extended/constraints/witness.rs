//! Optional V5. Each solver emits a closed arithmetic expression over
//! positions in the original text. The interpreter checks the expression
//! before returning a value. No expected result, fitting or cross-row state.
use super::{
    has, phrase, words, Deserialize, Digest, Hit, PlanBank, Problem, Proof, Serialize, Unit, N,
};
#[path = "witness/average.rs"]
mod average;
#[path = "witness/change.rs"]
mod change;
#[path = "witness/motion.rs"]
mod motion;
#[path = "witness/portion.rs"]
mod portion;
#[path = "witness/remainder.rs"]
mod remainder;
#[path = "witness/schedule.rs"]
mod schedule;
#[path = "witness/tariff.rs"]
mod tariff;

#[derive(Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Average,
    Portion,
    Motion,
    Schedule,
    Change,
    All,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct Policy {
    mode: Mode,
    parent: String,
}

impl PlanBank {
    /// Add just one family (for paired evaluation) or all disjoint witnesses.
    /// The V4 input remains usable for a byte-for-byte rollback.
    pub fn with_witnesses(mut self, mode: &str) -> Result<Self, &'static str> {
        if self.version != "SMLPLAN04" || self.constraint.is_none() || self.witness.is_some() {
            return Err("expected V4 parent");
        }
        let mode = match mode {
            "average" => Mode::Average,
            "portion" => Mode::Portion,
            "motion" => Mode::Motion,
            "schedule" => Mode::Schedule,
            "change" => Mode::Change,
            "all" => Mode::All,
            _ => return Err("expected average, portion, motion, schedule, change or all"),
        };
        let parent = Digest::of(&self.encode().ok_or("oversized parent")?).to_hex();
        self.version = "SMLPLAN05".into();
        self.witness = Some(Policy { mode, parent });
        self.encode().ok_or("oversized witness bank")?;
        Ok(self)
    }
    pub(in super::super) fn valid_layers(&mut self) -> bool {
        let Some(policy) = self.witness.take() else {
            return self.version != "SMLPLAN05" && self.valid_policy();
        };
        if self.version != "SMLPLAN05" || self.constraint.is_none() {
            return false;
        }
        self.version = "SMLPLAN04".into();
        let same = self.valid_policy()
            && self
                .encode()
                .is_some_and(|b| Digest::of(&b).to_hex() == policy.parent);
        self.version = "SMLPLAN05".into();
        self.witness = Some(policy);
        same
    }
}

// Construction is separate from evaluation. Constants are structural counts,
// percent scaling, or exact unit factors, never a proposed answer.
#[derive(Clone)]
enum Step {
    Source(usize),
    Scale(N),
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Abs,
    Floor,
}
#[derive(Clone)]
struct Expr(Vec<Step>);
fn src(i: usize) -> Expr {
    Expr(vec![Step::Source(i)])
}
fn num(i: i64) -> Expr {
    scale(N::int(i))
}
fn scale(n: N) -> Expr {
    Expr(vec![Step::Scale(n)])
}
fn sum(mut xs: impl Iterator<Item = Expr>) -> Option<Expr> {
    let first = xs.next()?;
    Some(xs.fold(first, Expr::add))
}
impl Expr {
    fn binary(mut self, rhs: Self, op: Step) -> Self {
        self.0.extend(rhs.0);
        self.0.push(op);
        self
    }
    fn add(self, rhs: Self) -> Self {
        self.binary(rhs, Step::Add)
    }
    fn sub(self, rhs: Self) -> Self {
        self.binary(rhs, Step::Sub)
    }
    fn mul(self, rhs: Self) -> Self {
        self.binary(rhs, Step::Mul)
    }
    fn div(self, rhs: Self) -> Self {
        self.binary(rhs, Step::Div)
    }
    fn pow(self, rhs: Self) -> Self {
        self.binary(rhs, Step::Pow)
    }
    fn abs(mut self) -> Self {
        self.0.push(Step::Abs);
        self
    }
    fn floor(mut self) -> Self {
        self.0.push(Step::Floor);
        self
    }
    fn in_units(self, from: Unit, to: Unit) -> Option<Self> {
        let factor = from.convert(N::ONE, to)?;
        Some(if factor == N::ONE {
            self
        } else {
            self.mul(scale(factor))
        })
    }
    fn proof(self, x: &Problem<'_>, name: &'static str) -> Option<Proof> {
        if self.0.len() > 96 {
            return None;
        }
        let mut stack: Vec<N> = Vec::new();
        let mut rpn = Vec::new();
        let mut sources = std::collections::BTreeMap::new();
        for step in self.0 {
            use Step::*;
            let (value, token) = match step {
                Source(i) => {
                    let h = x.hits.get(i)?;
                    let (key, raw) = if h.sid.is_some() {
                        ("p", x.p)
                    } else {
                        ("q", x.q)
                    };
                    if raw.get(h.range.clone())?.is_empty() {
                        return None;
                    }
                    let id = format!("n{i}");
                    sources.insert(id.clone(), (key, h.range.start, h.range.end, h.n.render()));
                    (h.n, id)
                }
                Scale(n) => (n, n.render()),
                Abs => (stack.pop()?.abs(), "abs".into()),
                Floor => (stack.pop()?.floor(), "floor".into()),
                op => {
                    let b = stack.pop()?;
                    let a = stack.pop()?;
                    let (v, t) = match op {
                        Add => (a.add(b)?, "+"),
                        Sub => (a.sub(b)?, "-"),
                        Mul => (a.mul(b)?, "*"),
                        Div => (a.div(b)?, "/"),
                        Pow => (a.pow(b)?, "^"),
                        _ => return None,
                    };
                    (v, t.into())
                }
            };
            stack.push(value);
            rpn.push(token);
        }
        if stack.len() != 1 || sources.is_empty() {
            return None;
        }
        let trace = serde_json::json!({"v":5,"sources":sources,"rpn":rpn});
        Proof::new(stack[0], name, trace.to_string())
    }
}

// Nearest lexical context is bounded by the adjacent magnitude and clause.
// This avoids binding the second rate or the question's unit to the first.
struct Frame<'a> {
    x: &'a Problem<'a>,
    h: &'a [Hit],
    q: &'a str,
    focus: &'a str,
    b: &'a str,
    left: Vec<String>,
    right: Vec<String>,
}
impl<'a> Frame<'a> {
    fn new(x: &'a Problem<'a>, input: &super::Reading<'_>) -> Option<Self> {
        let h = &x.hits;
        // A cheap lexical rejection avoids scanning every context for
        // unrelated inventory problems and already solved controls.
        let cues = &[
            "average",
            "averaged",
            "averages",
            "mean",
            "moyenne",
            "moyennes",
            "moyen",
            "percent",
            "percentage",
            "pourcentage",
            "mph",
            "kmh",
            "each",
            "every",
            "chaque",
            "overtime",
            "supplémentaires",
        ];
        if !h
            .iter()
            .any(|t| t.unit.is_some() || t.ratio || t.multiplier)
            && !has(&x.query, cues)
            && !has(&x.body, cues)
        {
            return None;
        }
        let mut currency = None;
        for u in h.iter().filter_map(|t| t.unit.filter(|u| u.money())).chain(
            x.query
                .split_whitespace()
                .filter_map(Unit::from)
                .filter(|u| u.money()),
        ) {
            if currency.replace(u.kind).is_some_and(|kind| kind != u.kind) {
                return None;
            }
        }
        let mut left = Vec::new();
        let mut right = Vec::new();
        for (i, t) in h.iter().enumerate() {
            let (tokens, mut start, mut end) = match t.sid {
                Some(s) => (input.passage_tokens(), x.spans[s].0, x.spans[s].1),
                None => (input.question_tokens(), 0, x.q.len()),
            };
            if let Some(prev) = i
                .checked_sub(1)
                .and_then(|j| h.get(j))
                .filter(|a| a.sid == t.sid)
            {
                start = prev.range.end
            }
            if let Some(next) = h.get(i + 1).filter(|a| a.sid == t.sid) {
                end = next.range.start
            }
            // Reuse the per-reading lexical scan. Boundaries are UTF-8 byte
            // offsets in the original field, never character or token IDs.
            let fragment = |lo: usize, hi: usize| {
                let a = tokens.partition_point(|w| w.lo < lo);
                let b = tokens.partition_point(|w| w.hi <= hi);
                Some(
                    tokens
                        .get(a..b)?
                        .iter()
                        .map(|t| t.lower.as_str())
                        .collect::<Vec<_>>()
                        .join(" "),
                )
            };
            left.push(fragment(start, t.range.start)?);
            right.push(fragment(t.range.end, end)?);
        }
        // Conditional clauses may carry quantities with their own units.
        let mut focus = x.query.as_str();
        for word in ["how ", "what ", "combien ", "quel ", "quelle "] {
            if let Some((_, rest)) = focus.rsplit_once(&format!(" {word}")) {
                focus = &focus[focus.len() - rest.len() - word.len()..];
            }
        }
        let focus = focus.split(" if ").next()?.split(" si ").next()?;
        Some(Self {
            x,
            h,
            q: &x.query,
            focus,
            b: &x.body,
            left,
            right,
        })
    }
    fn any(&self, terms: &[&str]) -> bool {
        has(self.q, terms) || has(self.b, terms)
    }
    fn contains(&self, terms: &[&str]) -> bool {
        phrase(self.q, terms) || phrase(self.b, terms)
    }
    fn plain(&self) -> bool {
        self.h
            .iter()
            .all(|h| !h.ratio && !h.multiplier && !h.percent)
    }
    fn proof(&self, name: &'static str, e: Expr) -> Option<Proof> {
        e.proof(self.x, name)
    }
}
impl Policy {
    pub(super) fn solve(&self, x: &Problem<'_>, input: &super::Reading<'_>) -> Option<Proof> {
        let f = Frame::new(x, input)?;
        if f.any(&[
            "approximately",
            "arrondi",
            "rounded",
            "median",
            "médiane",
            "unknown",
            "unless",
            "either",
            "minus",
        ]) {
            return None;
        }
        let mut chosen = None;
        for (mode, run) in [
            (
                Mode::Average,
                average::solve as fn(&Frame<'_>) -> Option<Proof>,
            ),
            (Mode::Portion, portion::solve),
            (Mode::Motion, motion::solve),
            (Mode::Schedule, schedule::solve),
            (Mode::Change, change::solve),
        ] {
            if self.mode != Mode::All && self.mode != mode {
                continue;
            }
            if let Some(answer) = run(&f) {
                if chosen.is_some() {
                    return None;
                }
                chosen = Some(answer);
            }
        }
        chosen
    }
}

#[cfg(test)]
mod tests {
    use super::super::Reading;
    use super::*;
    fn solve(q: &str, p: &str) -> Option<Proof> {
        let input = Reading::new(q, p);
        let problem = Problem::parse(&input)?;
        Policy {
            mode: Mode::All,
            parent: String::new(),
        }
        .solve(&problem, &input)
    }
    fn check(q: &str, p: &str, expected: i64, op: &str) {
        let proof = solve(q, p).unwrap_or_else(|| panic!("{q} / {p}"));
        assert_eq!((proof.value, proof.op), (N::int(expected), op), "{q} / {p}");
        let v: serde_json::Value = serde_json::from_str(&proof.trace).unwrap();
        assert_eq!(v["v"], 5);
        assert!(v["rpn"].as_array().unwrap().len() <= 96);
        assert!(!v["sources"].as_object().unwrap().is_empty());
    }
    #[test]
    fn sample_sizes_are_never_observations() {
        let q = "What is the average weight in grams?";
        let p="3 samples have an average weight of 12 grams. 9 samples have an average weight of 20 grams.";
        check(q, p, 18, "weighted_mean");
        check(q, &p.replace("3 samples", "9 samples"), 16, "weighted_mean");
        assert!(solve(q, &p.replace("20 grams", "20 meters")).is_none());
        assert!(solve("What is the average weight of all 15 samples in grams?", p).is_none());
        check(
            "Quelle note doit obtenir Inès au troisième examen pour une moyenne de 80 % ?",
            "Inès obtient 68 % et 82 % à ses examens.",
            90,
            "missing_observation",
        );
        assert!(solve(
            "What score does Ann need on her third test to get an average of 99%?",
            "Ann scored 60% and 80% on the first tests."
        )
        .is_none());
    }
    #[test]
    fn percentage_tracks_the_changing_population_and_the_question() {
        let p = "The club has 80 members. 25% are girls.";
        for (arrivals, target, expected) in [
            ("boys", "girls", 20),
            ("girls", "girls", 40),
            ("girls", "boys", 60),
            ("boys", "boys", 80),
        ] {
            check(
                &format!("If 20 {arrivals} join, what percentage of the members are {target}?"),
                p,
                expected,
                "population_percent",
            )
        }
        let p = "There are 50 beads. 5 beads are red. 15 beads are blue. The rest are green.";
        check(
            "What percentage of the beads are green?",
            p,
            60,
            "population_percent",
        );
        assert!(solve("What percentage of the beads are red?", p).is_none());
        assert!(solve(
            "What percentage of the beads are green?",
            &p.replace("15 beads", "65 beads")
        )
        .is_none());
    }
    #[test]
    fn additive_complements_never_consume_nested_fractions() {
        let q = "How many are yellow?";
        check(
            q,
            "A tray holds 80 tiles. 25% are white, 15% are black and the rest are yellow.",
            48,
            "disjoint_shares",
        );
        for bad in [
            "A tray holds 80 tiles. 25% are white. Half of the remaining tiles are yellow.",
            "A tray holds 80 tiles. 25% are white, 15% of the remainder are black and the rest are yellow.",
            "A tray holds 80 tiles. Half are white and the rest are red. One quarter of the red tiles turn yellow.",
            "A tray holds 80 tiles. 25% are white, 15% are black and a fifth are red. The rest are yellow.",
            "A tray holds 80 tiles. 25% are white, 95% are black and the rest are yellow.",
            "A tray holds 80 tiles. 25% are white, 15% are black and the rest are green.",
        ]{assert!(solve(q,bad).is_none(),"{bad}")}
    }
    #[test]
    fn velocity_uses_elapsed_time_and_distinguishes_a_target() {
        let p="The train runs at 36 kilometers per hour for 15 minutes and at 72 kilometers per hour for 45 minutes.";
        check(
            "What is the average speed in kilometers per hour?",
            p,
            63,
            "time_weighted_speed",
        );
        check("How far did it travel in meters?", p, 63000, "travel_legs");
        check(
            "How fast must she drive over the next 3 hours to get an average speed of 60 mph?",
            "A courier drives 40 mph for 3 hours.",
            80,
            "required_speed",
        );
        assert!(solve(
            "If Ana has a 2 mile head start, how long until Eva catches her?",
            "Ana runs 8 miles per hour. Eva runs 8 miles per hour."
        )
        .is_none());
        check("What was its average speed in m/s?","A tram runs at 36 kilometers per hour for 30 minutes and at 72 kilometers per hour for 30 minutes.",15,"time_weighted_speed");
        check("How many gallons of fuel did it use?","A van travels 12 miles per gallon. It drives 30 miles to town and another 18 miles to camp.",4,"fuel_for_route");
    }
    #[test]
    fn complete_and_partial_breaks_are_not_driving_time() {
        let p="A robot moves 8 meters in 2 minutes. After 7 minutes of movement it takes a 3 minute break.";
        for span in 1..=35 {
            let active = (0..span).filter(|i| i % 10 < 7).count();
            check(
                &format!("How many meters does the robot travel in {span} minutes?"),
                p,
                4 * active as i64,
                "interrupted_travel",
            );
        }
    }
    #[test]
    fn calendars_currencies_and_tariff_thresholds_are_checked() {
        let q = "How much does she pay for the first 2 years?";
        let p = "A pass costs $15 per month with a $40 initial fee.";
        check(q, p, 400, "initial_plus_recurring");
        assert!(solve(q, &p.replace("$40", "€40")).is_none());
        assert!(solve("How much does she pay for the first 45 days?", p).is_none());
        check("If she works 18 hours the first week and 24 hours the next week, how much did she earn?","She earns $10 an hour normally and $16 an hour for overtime. Hours over 20 in a week count as overtime.",444,"weekly_overtime");
        check("Combien de pages lit-il par semaine ?","Du lundi au vendredi il lit 12 pages chaque jour. Le week-end il lit 9 pages chaque jour.",78,"weekday_weekend");
        check(
            "How much does he earn per hour?",
            "He earns 25 cents per parcel. It takes him 30 seconds to process a parcel.",
            30,
            "piece_rate",
        );
    }
    #[test]
    fn first_observation_is_distinct_from_an_update() {
        check(
            "How many grams are left after 3 days?",
            "A sample weighs 64 grams. Each day its mass decreases by 50%.",
            8,
            "repeated_change",
        );
        check("How many letters did she write in total over 8 days?","On the first day she writes 5 letters. Each day she increases the number by 2 letters over the previous day.",96,"progression_total");
        check(
            "What was the initial mass in grams before the first decrease?",
            "Each day the mass decreases by 50%. After 3 days it is 20 grams.",
            160,
            "initial_state",
        );
        assert!(solve(
            "What was the initial mass at time zero in grams?",
            "Each day the mass decreases by 50%. After 3 days it is 20 grams."
        )
        .is_none());
        assert!(solve(
            "What was the initial mass in grams?",
            "Each day the mass decreases by 50%. After 3 days it is 20 grams."
        )
        .is_none());
        assert!(solve(
            "How many grams are left after 50 days?",
            "The mass is 96 grams. Every day it decreases by 50%."
        )
        .is_none());
    }
    #[test]
    fn trace_points_to_utf8_source_bytes_and_checks_arithmetic_bounds() {
        let q = "Combien a-t-elle dépensé en 6 semaines ?";
        let p = "Zoé achète un goûter à 7 euros pendant 3 jours par semaine.";
        let proof = solve(q, p).unwrap();
        assert_eq!(proof.value, N::int(126));
        let v: serde_json::Value = serde_json::from_str(&proof.trace).unwrap();
        for (id, raw, key, token) in [
            ("n0", p, "p", "7"),
            ("n1", p, "p", "3"),
            ("n2", q, "q", "6"),
        ] {
            let binding = &v["sources"][id];
            assert_eq!(binding[0], key);
            assert_eq!(binding[3], token);
            assert_eq!(
                &raw[binding[1].as_u64().unwrap() as usize..binding[2].as_u64().unwrap() as usize],
                token
            );
        }
        let x = Problem::parse(&Reading::new(q, p)).unwrap();
        for e in [
            num(5),
            src(7),
            src(0).div(num(0)),
            src(0).pow(num(33)),
            src(0).mul(num(999_999)),
            Expr(vec![Step::Add]),
            Expr(vec![Step::Source(0); 97]),
        ] {
            assert!(e.proof(&x, "test").is_none());
        }
    }
}
