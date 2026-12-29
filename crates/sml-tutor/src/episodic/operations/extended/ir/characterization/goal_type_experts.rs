//! Research-only typed goal proposals with bounded sparse Boolean ANF experts.
//! The features are source observations, not a closed semantic proof.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const BITS: usize = 32;
const MAX_LESSONS: usize = 256;
const MAX_TERMS: usize = 16;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dimension {
    Count,
    Money,
    Time,
    Length,
    Measure,
    Age,
    Rate,
    Percent,
    Other,
    Unknown,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Direct,
    Total,
    Difference,
    Remaining,
    Initial,
    Proportion,
    Bound,
    Rate,
    Unknown,
}
const DIMS: [Dimension; 10] = [
    Dimension::Count,
    Dimension::Money,
    Dimension::Time,
    Dimension::Length,
    Dimension::Measure,
    Dimension::Age,
    Dimension::Rate,
    Dimension::Percent,
    Dimension::Other,
    Dimension::Unknown,
];
const OPS: [Operation; 9] = [
    Operation::Direct,
    Operation::Total,
    Operation::Difference,
    Operation::Remaining,
    Operation::Initial,
    Operation::Proportion,
    Operation::Bound,
    Operation::Rate,
    Operation::Unknown,
];
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Label {
    pub dimension: Dimension,
    pub operation: Operation,
}
pub struct Lesson<'a> {
    pub document: usize,
    pub question: &'a str,
    pub label: Label,
}
#[derive(Debug, Serialize)]
pub struct GoalTypeReceipt {
    pub features: u64,
    pub dimension: Option<Dimension>,
    pub operation: Option<Operation>,
    pub dimension_candidates: Vec<Dimension>,
    pub operation_candidates: Vec<Operation>,
    pub admissible: bool,
}
#[derive(Debug, Serialize)]
struct Expert {
    terms: Vec<u64>,
    fit_correct: usize,
}
#[derive(Debug, Serialize)]
pub struct GoalExperts {
    #[serde(skip_serializing_if = "is_false")]
    scoped: bool,
    dims: Vec<Expert>,
    ops: Vec<Expert>,
    pub fit_docs: usize,
    pub feature_masks: usize,
    pub dimension_conflict_floor: usize,
    pub operation_conflict_floor: usize,
}
fn tokens(q: &str) -> Vec<String> {
    q.to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && !matches!(c, '$' | '%' | '€'))
        .filter(|x| !x.is_empty())
        .map(str::to_owned)
        .collect()
}
fn mask(q: &str) -> u64 {
    let t = tokens(q);
    let at = t.iter().rposition(|w| {
        matches!(
            w.as_str(),
            "how" | "what" | "which" | "calculate" | "determine" | "find"
        )
    });
    let Some(i) = at else {
        return 0;
    };
    let start = if i >= 2 && t[i - 2] == "at" && t[i - 1] == "least" {
        i - 2
    } else {
        i
    };
    let u = &t[start..];
    let any = |a: &[&str]| u.iter().any(|w| a.contains(&w.as_str()));
    let pair = |a: &str, b: &str| u.windows(2).any(|w| w[0] == a && w[1] == b);
    let flags = [
        true,
        pair("how", "many"),
        pair("how", "much"),
        pair("how", "long"),
        pair("how", "far") || pair("how", "farther"),
        pair("how", "old"),
        pair("how", "tall"),
        pair("how", "fast"),
        any(&[
            "money", "dollars", "dollar", "cents", "cent", "euros", "pounds", "profit", "cost",
            "price", "spend", "spent", "earn", "earned", "pay", "paid", "worth", "change", "$",
            "€",
        ]),
        any(&[
            "second", "seconds", "minute", "minutes", "hour", "hours", "day", "days", "week",
            "weeks", "month", "months", "year", "years", "time",
        ]),
        any(&[
            "mile",
            "miles",
            "kilometer",
            "kilometers",
            "metre",
            "metres",
            "meter",
            "meters",
            "feet",
            "foot",
            "inch",
            "inches",
            "distance",
            "length",
            "blocks",
            "yards",
            "yard",
        ]),
        any(&[
            "ounce",
            "ounces",
            "pound",
            "pounds",
            "kg",
            "kilograms",
            "gram",
            "grams",
            "gallon",
            "gallons",
            "liters",
            "litres",
            "cups",
            "cup",
            "bushels",
            "bushel",
            "weight",
            "weigh",
            "liquid",
        ]),
        any(&["age", "aged", "old", "older", "younger"]),
        pair("per", "hour")
            || pair("per", "minute")
            || pair("per", "second")
            || any(&["speed", "mph", "kmh"]),
        any(&["percent", "percentage", "%", "fraction", "proportion"]),
        any(&[
            "total",
            "together",
            "altogether",
            "combined",
            "sum",
            "everything",
        ]) || pair("in", "all"),
        any(&[
            "more",
            "less",
            "fewer",
            "difference",
            "farther",
            "older",
            "younger",
        ]),
        any(&["left", "remaining", "remain", "still", "rest"]),
        any(&["initial", "initially", "original", "originally"])
            || pair("start", "with")
            || pair("started", "with"),
        any(&["minimum", "maximum", "least", "most", "enough"]),
        any(&["not", "without", "unplaced", "unused"]),
        any(&["cost", "spend", "spent", "earn", "pay", "receive", "profit"]),
        t[..i].iter().any(|w| w == "if"),
        any(&["$", "€"]),
        any(&["than", "compared", "between"]),
        any(&["each", "per", "every", "weekly", "daily", "hourly"]),
        any(&["total", "sum"]),
        any(&["more", "less", "fewer"]),
        any(&["minimum", "maximum", "least"]),
        t[i] == "what" || t[i] == "which",
        matches!(t[i].as_str(), "calculate" | "determine" | "find"),
        any(&["amount", "number"]),
    ];
    flags
        .iter()
        .enumerate()
        .fold(0, |m, (j, &b)| if b { m | (1u64 << j) } else { m })
}
fn is_false(x: &bool) -> bool {
    !*x
}
/// Matched 32-bit replacement profile: preserve the principal whole-query
/// signals but replace nine redundant/global bits with explicit target-region
/// observations. No extra monomial search budget and no semantic pruning.
fn scoped_mask(q: &str) -> u64 {
    let m = mask(q);
    if m == 0 {
        return 0;
    }
    let t = tokens(q);
    let Some(i) = t.iter().rposition(|w| {
        matches!(
            w.as_str(),
            "how" | "what" | "which" | "calculate" | "determine" | "find"
        )
    }) else {
        return 0;
    };
    let aux = |w: &str| {
        matches!(
            w,
            "is" | "are"
                | "was"
                | "were"
                | "do"
                | "does"
                | "did"
                | "will"
                | "would"
                | "can"
                | "could"
                | "should"
                | "has"
                | "have"
                | "had"
        )
    };
    let (a, b) = if t[i] == "how" {
        let mut a = (i + 2).min(t.len());
        while t
            .get(a)
            .is_some_and(|x| matches!(x.as_str(), "more" | "less" | "fewer"))
        {
            a += 1;
        }
        let b = (a..t.len())
            .find(|&j| aux(&t[j]))
            .unwrap_or(t.len())
            .min(a + 8);
        (a, b)
    } else {
        let mut a = i + 1;
        while t
            .get(a)
            .is_some_and(|x| aux(x) || matches!(x.as_str(), "the" | "be" | "s"))
        {
            a += 1;
        }
        let b = (a..t.len())
            .find(|&j| {
                matches!(t[j].as_str(), "of" | "that" | "when" | "who" | "which") || aux(&t[j])
            })
            .unwrap_or(t.len())
            .min(a + 8);
        (a, b)
    };
    let target = &t[a..b];
    let any = |words: &[&str]| target.iter().any(|w| words.contains(&w.as_str()));
    let money = any(&[
        "money", "dollars", "dollar", "cents", "cent", "euros", "pounds", "profit", "cost",
        "price", "change", "$", "€",
    ]);
    let time = any(&[
        "second", "seconds", "minute", "minutes", "hour", "hours", "day", "days", "week", "weeks",
        "month", "months", "year", "years", "time",
    ]);
    let measure = any(&[
        "ounce",
        "ounces",
        "pound",
        "pounds",
        "kg",
        "kilograms",
        "gram",
        "grams",
        "gallon",
        "gallons",
        "liters",
        "litres",
        "cups",
        "cup",
        "bushels",
        "bushel",
        "weight",
        "liquid",
    ]);
    let length = any(&[
        "mile",
        "miles",
        "kilometer",
        "kilometers",
        "metre",
        "metres",
        "meter",
        "meters",
        "feet",
        "foot",
        "inch",
        "inches",
        "distance",
        "length",
        "blocks",
        "yards",
        "yard",
    ]);
    let percent = any(&["percent", "percentage", "%", "fraction", "proportion"]);
    let age = any(&["age", "aged", "old", "older", "younger"]);
    let generic = !target.is_empty() && !money && !time && !measure && !length && !percent && !age;
    let bits = [
        (21, !target.is_empty()),
        (23, money),
        (24, time),
        (26, measure),
        (27, length),
        (28, any(&["change"])),
        (29, generic),
        (30, percent),
        (31, age),
    ];
    bits.iter().fold(
        m,
        |v, &(j, b)| if b { v | (1u64 << j) } else { v & !(1u64 << j) },
    )
}
fn active(m: u64, term: u64) -> bool {
    m & term == term
}
fn predict(m: u64, e: &Expert) -> bool {
    e.terms.iter().fold(false, |y, &t| y ^ active(m, t))
}
fn monomials() -> Vec<u64> {
    let mut m = vec![0];
    m.extend((0..BITS).map(|i| 1u64 << i));
    for i in 0..BITS {
        for j in i + 1..BITS {
            m.push((1u64 << i) | (1u64 << j));
        }
    }
    m
}
fn fit_seed<C: Copy + Eq>(examples: &[(u64, C)], class: C, intercept: bool) -> Expert {
    let features = monomials();
    let mut predictions = vec![intercept; examples.len()];
    let mut terms = if intercept { vec![0] } else { vec![] };
    for _ in terms.len()..MAX_TERMS {
        let mut best = None;
        let mut best_gain = 0i32;
        for &term in &features {
            if terms.contains(&term) {
                continue;
            }
            let gain = examples
                .iter()
                .zip(&predictions)
                .filter(|((m, _), _)| active(*m, term))
                .map(|((_, y), p)| if *p == (*y == class) { -1 } else { 1 })
                .sum::<i32>();
            if gain > best_gain {
                best = Some(term);
                best_gain = gain;
            }
        }
        let Some(term) = best else {
            break;
        };
        terms.push(term);
        for ((m, _), p) in examples.iter().zip(&mut predictions) {
            *p ^= active(*m, term);
        }
    }
    let fit_correct = examples
        .iter()
        .zip(&predictions)
        .filter(|((_, y), p)| **p == (*y == class))
        .count();
    Expert { terms, fit_correct }
}
fn fit_expert<C: Copy + Eq>(examples: &[(u64, C)], class: C) -> Expert {
    let a = fit_seed(examples, class, false);
    let b = fit_seed(examples, class, true);
    if b.fit_correct > a.fit_correct
        || (b.fit_correct == a.fit_correct && b.terms.len() < a.terms.len())
    {
        b
    } else {
        a
    }
}
fn floor<C: Copy + Ord>(rows: &[(u64, C)]) -> usize {
    let mut groups: BTreeMap<u64, BTreeMap<C, usize>> = BTreeMap::new();
    for &(m, y) in rows {
        *groups.entry(m).or_default().entry(y).or_default() += 1;
    }
    groups
        .values()
        .map(|g| g.values().sum::<usize>() - g.values().max().copied().unwrap_or(0))
        .sum()
}
impl GoalExperts {
    pub fn fit(lessons: &[Lesson<'_>]) -> Result<Self, &'static str> {
        Self::fit_profile(lessons, false)
    }
    pub fn fit_scoped(lessons: &[Lesson<'_>]) -> Result<Self, &'static str> {
        Self::fit_profile(lessons, true)
    }
    fn fit_profile(lessons: &[Lesson<'_>], scoped: bool) -> Result<Self, &'static str> {
        if lessons.is_empty() || lessons.len() > MAX_LESSONS {
            return Err("fit budget");
        }
        let mut ids = BTreeSet::new();
        if lessons
            .iter()
            .any(|r| r.question.len() > 4096 || !ids.insert(r.document))
        {
            return Err("duplicate or oversized question");
        }
        let encode = if scoped { scoped_mask } else { mask };
        let d: Vec<_> = lessons
            .iter()
            .map(|l| (encode(l.question), l.label.dimension))
            .collect();
        let o: Vec<_> = lessons
            .iter()
            .map(|l| (encode(l.question), l.label.operation))
            .collect();
        Ok(Self {
            scoped,
            dims: DIMS.iter().map(|&c| fit_expert(&d, c)).collect(),
            ops: OPS.iter().map(|&c| fit_expert(&o, c)).collect(),
            fit_docs: lessons.len(),
            feature_masks: d.iter().map(|x| x.0).collect::<BTreeSet<_>>().len(),
            dimension_conflict_floor: floor(&d),
            operation_conflict_floor: floor(&o),
        })
    }
    pub fn propose(&self, q: &str) -> GoalTypeReceipt {
        let m = if q.len() <= 4096 {
            if self.scoped {
                scoped_mask(q)
            } else {
                mask(q)
            }
        } else {
            0
        };
        let dimension_candidates: Vec<_> = if m == 0 {
            vec![]
        } else {
            DIMS.iter()
                .zip(&self.dims)
                .filter_map(|(&k, e)| predict(m, e).then_some(k))
                .collect()
        };
        let operation_candidates: Vec<_> = if m == 0 {
            vec![]
        } else {
            OPS.iter()
                .zip(&self.ops)
                .filter_map(|(&k, e)| predict(m, e).then_some(k))
                .collect()
        };
        let dimension = match dimension_candidates.as_slice() {
            [d] if *d != Dimension::Unknown => Some(*d),
            _ => None,
        };
        let operation = match operation_candidates.as_slice() {
            [o] if *o != Operation::Unknown => Some(*o),
            _ => None,
        };
        GoalTypeReceipt {
            features: m,
            dimension,
            operation,
            dimension_candidates,
            operation_candidates,
            admissible: false,
        }
    }
}
/// Explicit lexical prior, not a semantic witness or production policy.
pub fn lexical_prior(q: &str) -> Label {
    let m = mask(q);
    let f = |i| active(m, 1u64 << i);
    let dimension = if m == 0 {
        Dimension::Unknown
    } else if f(14) {
        Dimension::Percent
    } else if f(5) || f(12) {
        Dimension::Age
    } else if f(7) || f(13) {
        Dimension::Rate
    } else if f(8) {
        Dimension::Money
    } else if f(3) || f(9) {
        Dimension::Time
    } else if f(4) || f(6) || f(10) {
        Dimension::Length
    } else if f(11) {
        Dimension::Measure
    } else if f(1) {
        Dimension::Count
    } else {
        Dimension::Unknown
    };
    let operation = if m == 0 {
        Operation::Unknown
    } else if f(19) {
        Operation::Bound
    } else if f(16) {
        Operation::Difference
    } else if f(17) || f(20) {
        Operation::Remaining
    } else if f(18) {
        Operation::Initial
    } else if f(14) {
        Operation::Proportion
    } else if f(15) {
        Operation::Total
    } else if f(25) {
        Operation::Rate
    } else {
        Operation::Direct
    };
    Label {
        dimension,
        operation,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn learns_sparse_boolean_experts_without_admission() {
        let lessons = [
            Lesson {
                document: 0,
                question: "How many washers does Ada have?",
                label: Label {
                    dimension: Dimension::Count,
                    operation: Operation::Direct,
                },
            },
            Lesson {
                document: 1,
                question: "How many more washers does Ada have?",
                label: Label {
                    dimension: Dimension::Count,
                    operation: Operation::Difference,
                },
            },
            Lesson {
                document: 2,
                question: "How much money does Ada have?",
                label: Label {
                    dimension: Dimension::Money,
                    operation: Operation::Direct,
                },
            },
            Lesson {
                document: 3,
                question: "How much more money does Ada have?",
                label: Label {
                    dimension: Dimension::Money,
                    operation: Operation::Difference,
                },
            },
        ];
        let g = GoalExperts::fit(&lessons).unwrap();
        for l in &lessons {
            let r = g.propose(l.question);
            assert_eq!(
                (r.dimension, r.operation),
                (Some(l.label.dimension), Some(l.label.operation))
            );
            assert!(!r.admissible);
        }
        let r = g.propose("How many more washers does Bea have?");
        assert_eq!(
            (r.dimension, r.operation),
            (Some(Dimension::Count), Some(Operation::Difference))
        );
        assert!(!r.admissible);
        assert!(g.propose("Ada has 6 washers.").dimension.is_none());
    }
    #[test]
    fn same_encoding_conflict_is_measured() {
        let lessons = [
            Lesson {
                document: 0,
                question: "How much does Ada have?",
                label: Label {
                    dimension: Dimension::Money,
                    operation: Operation::Direct,
                },
            },
            Lesson {
                document: 1,
                question: "How much does Bea have?",
                label: Label {
                    dimension: Dimension::Measure,
                    operation: Operation::Direct,
                },
            },
        ];
        let g = GoalExperts::fit(&lessons).unwrap();
        assert_eq!(g.dimension_conflict_floor, 1);
        assert_eq!(g.operation_conflict_floor, 0);
    }
    #[test]
    fn contextual_units_are_not_requested_units() {
        // Distinctions exposed by fit collision audit; same 32-bit budget.
        let a = "How many minutes did Ada exercise in total?";
        let b = "How many customers did Ada serve that day in total?";
        assert_eq!(mask(a), mask(b));
        assert_ne!(scoped_mask(a), scoped_mask(b));
        let a = "How much time does Ada want to spend during one week?";
        let b = "How much does Ada pay for the first year?";
        assert_eq!(mask(a), mask(b));
        assert_ne!(scoped_mask(a), scoped_mask(b));
        let a = "If Ada sold 3 items, how much did Ada earn?";
        let b = "If Ada brought 25 dollars, how much change will Ada receive?";
        assert_eq!(mask(a), mask(b));
        assert_ne!(scoped_mask(a), scoped_mask(b));
    }
}
