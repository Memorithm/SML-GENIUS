//! Optional CPU reader. Keep integer lessons immutable. Never execute
//! a scalar calculation behind an ANF receipt or consult evaluation labels.
use super::{mentions, text, Answer, Digest, Problem, Selector, BUDGET};
#[path = "extended/expression.rs"]
mod expression;
#[path = "extended/ground.rs"]
mod ground;
#[path = "extended/ir.rs"]
pub mod ir;
#[path = "extended/number.rs"]
mod number;
#[path = "extended/plans.rs"]
pub mod plans;
#[path = "extended/reading.rs"]
mod reading;
use reading::Reading;
#[path = "extended/scan.rs"]
mod scan;
#[path = "extended/scores.rs"]
mod scores;
#[path = "extended/story.rs"]
mod story;
#[path = "extended/units.rs"]
mod units;

use number::N;

/// Arithmetic-only API, no lesson, model prediction or I/O. A semicolon
/// separates function arguments. The decimal-comma locale is explicit.
pub fn calculate(input: &str, french: bool) -> Option<String> {
    expression::calculate(input, french).map(N::render)
}

fn localized(q: &str) -> bool {
    q.split(|c: char| !c.is_alphabetic()).any(|x| {
        matches!(
            x,
            "combien"
                | "quel"
                | "quelle"
                | "quelles"
                | "quels"
                | "est"
                | "calcule"
                | "calculer"
                | "résoudre"
                | "résous"
                | "convertis"
                | "convertir"
                | "moyenne"
                | "médiane"
                | "quelques"
        )
    })
}
fn clock(t: &str) -> Option<N> {
    let (a, b) = t.split_once(':')?;
    if !(1..=2).contains(&a.len())
        || b.len() != 2
        || !a.bytes().chain(b.bytes()).all(|x| x.is_ascii_digit())
    {
        return None;
    }
    let (h, m) = (a.parse::<i64>().ok()?, b.parse::<i64>().ok()?);
    (h < 24 && m < 60).then_some(N::int(60 * h + m))
}
fn elapsed(q: &str, p: &str) -> Option<N> {
    let times = text::tokenize(p)
        .into_iter()
        .filter(|x| x.lower.chars().any(|c| c.is_ascii_digit()))
        .map(|w| clock(&w.lower))
        .collect::<Option<Vec<_>>>()?;
    let [a, b] = times.as_slice() else {
        return None;
    };
    if p.split(|x: char| !x.is_alphabetic())
        .any(|w| matches!(w, "am" | "pm"))
    {
        return None;
    }
    let mut diff = b.sub(*a)?;
    if p.contains("next day") || p.contains("lendemain") || p.contains("overnight") {
        diff = diff.add(N::int(1440))?;
    }
    if diff < N::ZERO {
        return None;
    }
    if q.contains("minute") {
        Some(diff)
    } else if q.contains("hour") || q.contains("heure") {
        diff.div(N::int(60))
    } else if q.contains("second") {
        diff.mul(N::int(60))
    } else {
        None
    }
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct ExtendedScore {
    pub rows: usize,
    pub emitted: usize,
    pub exact: usize,
}

impl Selector {
    fn checked_replay(&self, q: &str, p: &str) -> Option<Answer> {
        let problem = Problem::parse_with_policy(q, p, self.linked(), true)?;
        problem.answer(self.prediction(&problem)?)
    }

    /// Extended, bounded scalar evaluation for a decoded V1/V2 selector.
    /// A named calculation uses the passage as its complete expression.
    pub fn predict_extended(&self, q: &str, p: &str) -> Option<Answer> {
        self.predict_reading(&Reading::new(q, p))
    }
    fn predict_reading(&self, input: &Reading) -> Option<Answer> {
        let (q, p) = input.sources();
        if q.len() > 2048
            || p.len() > 16384
            || q.trim().is_empty()
            || p.trim().is_empty()
            || q.chars().chain(p.chars()).any(char::is_control)
        {
            return None;
        }
        let spans = input.spans();
        let make = |operator: &'static str, n: N, evidence: Vec<usize>| {
            let bytes = evidence
                .iter()
                .map(|&i| spans[i].1 - spans[i].0)
                .sum::<usize>();
            (!evidence.is_empty() && bytes <= BUDGET).then(|| Answer {
                text: n.render(),
                operator,
                evidence,
            })
        };
        let question = q
            .trim()
            .trim_end_matches(['?', '.', '!'])
            .trim()
            .to_lowercase();
        let fr = localized(&question);
        if matches!(
            question.as_str(),
            "calculate"
                | "evaluate"
                | "solve"
                | "calcule"
                | "calculer"
                | "résous"
                | "résoudre"
                | "évalue"
                | "évaluer"
        ) {
            let n = expression::calculate(p, fr)?;
            return make(
                if p.starts_with("let ") || p.starts_with("soit ") {
                    "program"
                } else if p.contains('=') {
                    "linear"
                } else {
                    "expression"
                },
                n,
                (0..spans.len()).collect(),
            );
        }
        if let Some(days) = ground::elapsed_days(&question, p) {
            return make("elapsed_days", days, (0..spans.len()).collect());
        }
        if p.contains(':')
            && p.split_once(':').is_some_and(|(a, b)| {
                a.ends_with(|c: char| c.is_ascii_digit())
                    && b.starts_with(|c: char| c.is_ascii_digit())
            })
        {
            let n = elapsed(&question, &p.to_lowercase())?;
            return make("elapsed", n, (0..spans.len()).collect());
        }
        let parsed = input.numbers(fr)?;
        let a = &parsed.hits;
        let count = parsed.passage_count;
        let mut evidence = a.iter().filter_map(|x| x.sid).collect::<Vec<_>>();
        evidence.dedup();
        let tokens = input.question_tokens();
        if !parsed.supported {
            return None;
        }
        if scores::request(tokens) {
            return make(
                "bounded_score",
                scores::solve(tokens, p, a, count)?,
                evidence,
            );
        }
        let plain = a
            .iter()
            .all(|t| !t.ratio && t.n.whole() && !t.spelled && t.n >= N::ZERO);
        if let Some((op, noun)) = mentions::intent(tokens) {
            // Preserve the guarded two-argument rules including distractors.
            // Longer grounded lists require distinct source sentences.
            let exact = a.iter().all(|x| x.noun == noun);
            let pack = a.iter().any(|x| {
                x.after
                    .split_whitespace()
                    .chain(x.before.split_whitespace())
                    .any(|w| {
                        matches!(
                            w,
                            "each"
                                | "every"
                                | "par"
                                | "chaque"
                                | "chacun"
                                | "chacune"
                                | "per"
                                | "packs"
                                | "boxes"
                                | "boîtes"
                        )
                    })
            });
            if op == super::ADD
                && exact
                && count >= 3
                && count == a.len()
                && evidence.len() == count
            {
                let mut seen = std::collections::BTreeSet::new();
                for &i in &evidence {
                    let (lo, hi) = spans[i];
                    let key = text::tokenize(&p[lo..hi]).into_iter().next()?;
                    if !key.capital || !seen.insert(key.lower) {
                        return None;
                    }
                }
            } else if plain && !pack && count == a.len() && !a.iter().all(|t| t.unit.is_some()) {
                return self.checked_replay(q, p);
            }
        }
        if let [v] = a.as_slice() {
            if v.spelled
                && v.unit.is_none()
                && v.n.whole()
                && !v.ratio
                && tokens.iter().any(|w| w.lemma == v.noun)
                && !tokens
                    .iter()
                    .any(|w| matches!(w.lower.as_str(), "each" | "per" | "chacun" | "par"))
            {
                return make("integer", v.n, evidence);
            }
        }
        if let Some((op, value)) = story::program(q, p, a) {
            return make(op, value, evidence);
        }
        // Never reinterpret a refused computation as a successful partial read.
        if a.len() != count
            || count > 1
            || !plain
            || a.iter().any(|x| x.unit.is_some() || x.n > N::int(999_999))
            || question.split_whitespace().any(|w| {
                matches!(
                    w,
                    "each"
                        | "per"
                        | "chacun"
                        | "par"
                        | "équitablement"
                        | "convert"
                        | "convertir"
                        | "percent"
                        | "percentage"
                        | "pourcentage"
                )
            })
        {
            return None;
        }
        self.checked_replay(q, p)
    }

    /// The answer column is parsed only after inference. Refusals count in rows.
    pub fn evaluate_extended(&self, data: &str) -> Result<ExtendedScore, &'static str> {
        if self.training == Digest::of(data.as_bytes()) {
            return Err("same split");
        }
        let mut report = ExtendedScore::default();
        for line in data.lines() {
            let (q, rest) = line.split_once('\t').ok_or("question")?;
            let (p, label) = rest.split_once('\t').ok_or("passage")?;
            if label.contains('\t') || q.trim().is_empty() || p.trim().is_empty() {
                return Err("malformed numeric record");
            }
            let answer = self.predict_extended(q, p);
            let expected = N::parse(label, false).ok_or("exact numeric gold")?.render();
            report.rows += 1;
            report.emitted += usize::from(answer.is_some());
            report.exact += usize::from(answer.is_some_and(|a| a.text == expected));
        }
        Ok(report)
    }
}
