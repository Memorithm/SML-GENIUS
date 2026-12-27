//! Optional weak supervision for selecting multi-step programs. The catalog
//! is closed, versioned and generated without examples. No gold number,
//! text, example ID, per-operand value or executable code is stored.
use super::{
    localized, number::N, scan::Hit, text, Answer, Digest, ExtendedScore, Reading, Selector, BUDGET,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;
#[path = "constraints.rs"]
mod constraints;
#[path = "equations.rs"]
mod equations;
#[path = "populations.rs"]
mod populations;
#[path = "probes.rs"]
mod probes;
pub use probes::LessonProbe;
#[path = "rates.rs"]
mod rates;
#[path = "relations.rs"]
mod relations;
#[path = "skills.rs"]
mod skills;
const CAP: usize = 8192;
const FEATURES: usize = 128;
const MAX_HITS: usize = 6;
const MAX_PLANS: usize = 24;
pub const IMAGE_CAP: usize = 8 << 20;

#[derive(Clone, Debug)]
enum Formula {
    Term(usize),
    Pair(u8, Box<Formula>, Box<Formula>),
}
impl Formula {
    fn binary(op: u8, a: &Self, b: &Self) -> Self {
        Self::Pair(op, Box::new(a.clone()), Box::new(b.clone()))
    }
    fn eval(&self, v: &[N]) -> Option<N> {
        match self {
            Self::Term(i) => v.get(*i).copied(),
            Self::Pair(op, l, r) => {
                let (x, y) = (l.eval(v)?, r.eval(v)?);
                match op {
                    0 => x.add(y),
                    1 => x.mul(y),
                    2 => x.sub(y),
                    3 => y.sub(x),
                    4 => x.div(y),
                    5 => y.div(x),
                    6 => x.mul(N::ONE.add(y)?),
                    7 => x.mul(N::ONE.sub(y)?),
                    8 => y.mul(N::ONE.add(x)?),
                    9 => y.mul(N::ONE.sub(x)?),
                    10 => x.add(x)?.add(y),
                    11 => x.add(x)?.sub(y),
                    12 => x.div(N::ONE.add(y)?),
                    13 => x.div(N::ONE.sub(y)?),
                    14 => x.sub(y)?.div(N::int(2)),
                    15 => x.add(y)?.div(N::int(2)),
                    16 => x.mul(y.sub(N::ONE)?),
                    _ => None,
                }
            }
        }
    }
    fn describe(&self) -> String {
        match self {
            Self::Term(i) => format!("n{}", i + 1),
            Self::Pair(op, l, r) => {
                let (x, y) = (l.describe(), r.describe());
                match op {
                    0 => format!("({x}+{y})"),
                    1 => format!("({x}*{y})"),
                    2 => format!("({x}-{y})"),
                    3 => format!("({y}-{x})"),
                    4 => format!("({x}/{y})"),
                    5 => format!("({y}/{x})"),
                    6 => format!("({x}*(1+{y}))"),
                    7 => format!("({x}*(1-{y}))"),
                    8 => format!("({y}*(1+{x}))"),
                    9 => format!("({y}*(1-{x}))"),
                    10 => format!("(2*{x}+{y})"),
                    11 => format!("(2*{x}-{y})"),
                    12 => format!("({x}/(1+{y}))"),
                    13 => format!("({x}/(1-{y}))"),
                    14 => format!("(({x}-{y})/2)"),
                    15 => format!("(({x}+{y})/2)"),
                    _ => format!("({x}*({y}-1))"),
                }
            }
        }
    }
}
fn catalog(n: usize, expand: bool) -> Vec<Formula> {
    let mut out = Vec::new();
    if !(2..=MAX_HITS).contains(&n) {
        return out;
    }
    let t = (0..n).map(Formula::Term).collect::<Vec<_>>();
    // All contiguous groups up to four terms, plus crossed pairs.
    fn ordered(terms: &[Formula]) -> Vec<Formula> {
        if terms.len() == 1 {
            return terms.to_vec();
        }
        let mut v = vec![];
        for split in 1..terms.len() {
            let (left, right) = (ordered(&terms[..split]), ordered(&terms[split..]));
            for a in &left {
                for b in &right {
                    for op in 0..6 {
                        v.push(Formula::binary(op, a, b))
                    }
                }
            }
        }
        v
    }
    if n <= 4 {
        out.extend(ordered(&t));
        if n == 2 {
            for op in 6..10 {
                out.push(Formula::binary(op, &t[0], &t[1]))
            }
        } else if n == 3 {
            for [i, j, k] in [[0, 2, 1], [0, 1, 2], [1, 2, 0]] {
                for op in 0..10 {
                    let inner = Formula::binary(op, &t[i], &t[j]);
                    for outer in 0..10 {
                        out.push(Formula::binary(outer, &inner, &t[k]))
                    }
                }
            }
        } else {
            for [i, j, k, l] in [[0, 2, 1, 3], [0, 3, 1, 2]] {
                for a in 0..6 {
                    for b in 0..6 {
                        for c in 0..6 {
                            out.push(Formula::binary(
                                c,
                                &Formula::binary(a, &t[i], &t[j]),
                                &Formula::binary(b, &t[k], &t[l]),
                            ))
                        }
                    }
                }
            }
        }
    } else {
        // Five or six terms: fixed budget, left folds and factored groups.
        let mut prefix = vec![t[0].clone()];
        for term in &t[1..] {
            let mut next = Vec::new();
            for x in prefix {
                for op in [0, 1, 2, 4] {
                    next.push(Formula::binary(op, &x, term))
                }
            }
            prefix = next;
        }
        out.extend(prefix);
        for size in [2, 3] {
            for inner in [0, 1, 2, 4] {
                let grouped = t
                    .chunks(size)
                    .map(|g| {
                        g[1..]
                            .iter()
                            .fold(g[0].clone(), |v, r| Formula::binary(inner, &v, r))
                    })
                    .collect::<Vec<_>>();
                out.extend(ordered(&grouped));
            }
        }
    }
    if expand {
        relations::expand(&mut out, &t);
    }
    // Collapse duplicate arithmetic forms on two fixed probes before
    // training. This is a compression heuristic, not a proof of identity.
    let probes = [[2, 3, 5, 7, 11, 13], [17, 29, 43, 61, 97, 131]].map(|r| r.map(N::int));
    let mut seen = BTreeSet::new();
    out.retain(|f| seen.insert(probes.each_ref().map(|p| f.eval(p))));
    out
}
static PROGRAMS: LazyLock<Vec<Vec<Formula>>> =
    LazyLock::new(|| (0..=MAX_HITS).map(|n| catalog(n, false)).collect());
static RELATIONS: LazyLock<Vec<Vec<Formula>>> =
    LazyLock::new(|| (0..=MAX_HITS).map(|n| catalog(n, true)).collect());

enum Route {
    Other,
    Refuse,
    Solved(&'static str, N, String),
}

struct Example {
    hits: Vec<Hit>,
    numbers: Vec<N>,
    features: Vec<u16>,
    evidence: Vec<usize>,
}
fn feature(slot: usize, s: &str) -> u16 {
    let id = super::super::word(s);
    (id.rotate_left(7) ^ id ^ (slot as u32).wrapping_mul(40503)) as u16
}
fn semantics(s: &str) -> Option<&'static str> {
    Some(match s {
        "left" | "remain" | "remaining" | "still" | "restent" | "reste" | "restant" => "remainder",
        "times" | "double" | "triple" | "twice" | "fois" => "multiple",
        "lost" | "gave" | "spent" | "ate" | "used" | "sold" | "paid" | "removed" | "donated"
        | "bought" | "spends" | "pays" | "donne" | "vend" => "out",
        "earn" | "earns" | "receive" | "added" | "buys" | "achète" | "gagne" => "in",
        "each" | "every" | "per" | "chacun" | "chaque" | "par" | "apiece" => "rate",
        "day" | "days" | "daily" | "hour" | "hours" | "week" | "weeks" | "minute" | "minutes"
        | "month" | "months" | "year" | "years" | "jours" | "semaine" => "time",
        "increases" | "raise" | "increase" | "interest" | "increased" | "grew" | "growth"
        | "markup" | "tax" | "tip" | "hausse" | "tva" => "increase",
        "decrease" | "decreased" | "percent" | "off" | "sale" | "discount" | "remise"
        | "réduction" => "decrease",
        "more" | "fewer" | "less" | "difference" | "extra" | "than" | "farther" | "moins"
        | "plus" => "compare",
        "overall" | "total" | "all" | "combined" | "together" | "altogether" | "sum"
        | "ensemble" => "together",
        "money" | "price" | "cost" | "worth" | "costs" | "dollars" | "euros" | "change"
        | "prix" => "money",
        "shared" | "share" | "split" | "divided" | "equally" | "partage" => "divide",
        _ => return None,
    })
}
fn features(q: &[text::Token], hits: &[Hit]) -> Vec<u16> {
    let mut f = BTreeSet::new();
    // Fixed vocabulary avoids persisting names and raw vocabulary.
    const CUES:&str="how many more fewer less most extra another all together total altogether sum combined both remain remaining left after before originally now difference average rate per each every daily week days hour hours weeks month year times double twice triple half additional cost price for paid buy buys money dollars spend spent earn make makes change profit save sells sold sale discount increased increase decrease percent same equal equally split shared into divided each enough needs take gave lost eaten uses used plus minus part other time distance fast speed old length width square area long needed autant chacun par total reste combien chaque prix différence ensemble";
    let cue = |w: &str| CUES.split_ascii_whitespace().any(|c| c == w);
    for w in q.iter().filter(|w| cue(&w.lower)) {
        f.insert(feature(0, &w.lower));
    }
    for w in q.iter().filter_map(|t| semantics(&t.lower)) {
        f.insert(feature(55, w));
    }
    for (i, t) in hits.iter().enumerate() {
        for role in t
            .before
            .split_whitespace()
            .rev()
            .take(4)
            .filter_map(semantics)
        {
            f.insert(feature(120 + i * 2, role));
        }
        for role in t.after.split_whitespace().take(4).filter_map(semantics) {
            f.insert(feature(121 + i * 2, role));
        }
        if t.n < N::ONE {
            f.insert(feature(150 + i, "portion"));
        }
        if t.n == N::ONE {
            f.insert(feature(150 + i, "single"));
        }
        let base = i * 8 + 1;
        if t.sid.is_none() {
            f.insert(feature(base, "query"));
        }
        if t.ratio {
            f.insert(feature(base, "ratio"));
        }
        if t.percent {
            f.insert(feature(base, "percent"));
        }
        if t.spelled {
            f.insert(feature(base, "word"));
        }
        if let Some(unit) = t.unit {
            f.insert(feature(base + 1, unit.kind));
        }
        if !t.noun.is_empty() && q.iter().any(|w| w.lemma == t.noun) {
            f.insert(feature(base, "named"));
        }
        for w in t.before.split_whitespace().rev().take(3).filter(|w| cue(w)) {
            f.insert(feature(base + 2, w));
        }
        for w in t.after.split_whitespace().take(3).filter(|w| cue(w)) {
            f.insert(feature(base + 3, w));
        }
        for (j, h) in hits[..i].iter().enumerate() {
            let id = 64 + i * MAX_HITS + j;
            if !h.noun.is_empty() && h.noun == t.noun {
                f.insert(feature(id, "noun"));
            }
            if t.sid == h.sid {
                f.insert(feature(id, "same"));
            }
            if t.n > N::ZERO
                && h.n > N::ZERO
                && t.n.max(h.n).div(t.n.min(h.n)).is_some_and(N::whole)
            {
                f.insert(feature(id, "divisible"));
            }
            if t.n < h.n {
                f.insert(feature(id, "smaller"));
            }
        }
    }
    f.into_iter().take(FEATURES).collect()
}
fn example(q: &str, p: &str) -> Option<Example> {
    parsed_example(&Reading::new(q, p))
}
fn parsed_example(input: &Reading) -> Option<Example> {
    let (q, p) = input.sources();
    if q.trim().is_empty()
        || p.trim().is_empty()
        || q.len() > 2048
        || p.len() > 16384
        || q.chars().chain(p.chars()).any(char::is_control)
    {
        return None;
    }
    let spans = input.spans();
    let parsed = input.numbers(localized(&q.to_lowercase()))?;
    let hits = &parsed.hits;
    let query = input.question_tokens();
    if !(2..=MAX_HITS).contains(&hits.len())
        || query.len() < 4
        || !parsed.supported
        || hits.iter().any(|x| x.n <= N::ZERO)
    {
        return None;
    }
    let currencies = hits
        .iter()
        .filter_map(|x| x.unit)
        .filter(|u| u.money())
        .map(|u| u.kind)
        .collect::<BTreeSet<_>>();
    // A positive whole number is insufficient evidence for combining
    // incompatible dimensions. A heterogeneous rate must be explicit.
    let kinds = hits
        .iter()
        .filter_map(|x| x.unit)
        .map(|u| u.kind)
        .collect::<BTreeSet<_>>();
    let relation = |w: &text::Token| {
        matches!(
            w.lower.as_str(),
            "per"
                | "each"
                | "every"
                | "speed"
                | "rate"
                | "chaque"
                | "par"
                | "vitesse"
                | "chacun"
                | "chacune"
        )
    };
    let explicit_rate = query.iter().any(relation) || input.passage_tokens().iter().any(relation);
    if currencies.len() > 1 || (kinds.len() > 1 && !explicit_rate && currencies.is_empty()) {
        return None;
    }
    if !currencies.is_empty()
        && query
            .iter()
            .filter_map(|t| super::units::Unit::from(&t.lower))
            .any(|u| u.money() && !currencies.contains(u.kind))
    {
        return None;
    }
    let mut evidence = hits.iter().filter_map(|x| x.sid).collect::<Vec<_>>();
    evidence.dedup();
    if evidence
        .iter()
        .map(|&i| spans[i].1 - spans[i].0)
        .sum::<usize>()
        > BUDGET
    {
        return None;
    }
    Some(Example {
        numbers: hits.iter().map(|x| x.n).collect(),
        features: features(query, hits),
        hits: hits.clone(),
        evidence,
    })
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Support {
    arity: u8,
    features: Vec<u16>,
    formulas: Vec<u16>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanBank {
    version: String,
    training: String,
    rows: Vec<Support>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ranker: Option<relations::Ranker>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    skills: Option<skills::Memory>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    constraint: Option<constraints::Policy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    witness: Option<constraints::witness::Policy>,
}

impl PlanBank {
    /// Weak supervision uses only the supplied training split. Ambiguous
    /// observations split their vote across all consistent formulas.
    pub fn fit(data: &str) -> Result<Self, &'static str> {
        Self::train(data, false)
    }
    /// Fit a new, explicit V2 bank. No change to a V1 image or selector.
    pub fn fit_relations(data: &str) -> Result<Self, &'static str> {
        Self::train(data, true)
    }
    fn train(data: &str, expand: bool) -> Result<Self, &'static str> {
        let mut rows = Vec::new();
        let mut lessons = Vec::new();
        let catalog = if expand { &RELATIONS } else { &PROGRAMS };
        for (i, line) in data.lines().enumerate() {
            if i >= CAP {
                return Err("training cap");
            }
            let (record, correction) = if expand && line.matches('\t').count() == 3 {
                let (record, program) = line.rsplit_once('\t').ok_or("training record")?;
                (record, Some(program))
            } else {
                (line, None)
            };
            let (q, p, y) = super::super::row(record)?;
            let Some(x) = example(q, p) else {
                if correction.is_some() {
                    return Err("unsupported correction");
                }
                continue;
            };
            let n = x.numbers.len();
            let guard = expand.then(|| relations::Constraints::new(q, p, &x.hits));
            let candidates = catalog[n]
                .iter()
                .enumerate()
                .filter(|(_, f)| guard.as_ref().is_none_or(|g| g.permits(f)))
                .filter(|(_, f)| f.eval(&x.numbers) == Some(N::int(y.into())))
                // Match a canonical catalogue entry, never execute a user program.
                .filter(|(_, f)| correction.is_none_or(|expr| f.describe() == expr))
                .map(|(i, _)| i as u16)
                .take(MAX_PLANS + 1)
                .collect::<Vec<_>>();
            if correction.is_some() && (candidates.len() != 1 || !(1..=999_999).contains(&y)) {
                return Err("invalid or inconsistent correction");
            }
            if !candidates.is_empty() && candidates.len() <= MAX_PLANS && !x.features.is_empty() {
                if expand {
                    lessons.push((q, p));
                }
                rows.push(Support {
                    arity: n as u8,
                    features: x.features,
                    formulas: candidates,
                })
            }
        }
        if rows.is_empty() {
            return Err("no training support");
        }
        Ok(Self {
            version: if expand { "SMLPLAN02" } else { "SMLPLAN01" }.into(),
            ranker: if expand {
                Some(relations::Ranker::fit(&rows, lessons, data)?)
            } else {
                None
            },
            skills: None,
            constraint: None,
            witness: None,
            training: Digest::of(data.as_bytes()).to_hex(),
            rows,
        })
    }
    fn catalog(&self, n: usize) -> &'static [Formula] {
        if self.ranker.is_some() {
            &RELATIONS[n]
        } else {
            &PROGRAMS[n]
        }
    }
    pub fn support(&self) -> usize {
        self.rows.len()
    }
    pub fn encode(&self) -> Option<Vec<u8>> {
        let b = serde_json::to_vec(self).ok()?;
        (b.len() <= IMAGE_CAP).then_some(b)
    }
    pub fn decode(bytes: &[u8], expected: Digest) -> Option<Self> {
        if bytes.len() > IMAGE_CAP || Digest::of(bytes) != expected {
            return None;
        }
        let mut bank: Self = serde_json::from_slice(bytes).ok()?;
        if !bank.valid_layers() {
            return None;
        }
        fn valid<T: Ord>(v: &[T], max: usize) -> bool {
            !v.is_empty() && v.len() <= max && v.windows(2).all(|p| p[0] < p[1])
        }
        let valid_version = match (&*bank.version, &bank.ranker, &bank.skills) {
            ("SMLPLAN01", None, None) => true,
            ("SMLPLAN02", Some(r), None) => r.valid(),
            ("SMLPLAN03" | "SMLPLAN04" | "SMLPLAN05", ranker, Some(memory)) => {
                ranker.as_ref().is_none_or(|r| r.valid()) && memory.valid(&bank)
            }
            _ => false,
        };
        if !valid_version
            || bank.rows.is_empty()
            || bank.rows.len() > CAP
            || Digest::from_hex(&bank.training)? == Digest::ZERO
            || bank.rows.iter().any(|s| {
                let n = s.arity as usize;
                !(2..=MAX_HITS).contains(&n)
                    || !valid(&s.features, FEATURES)
                    || !valid(&s.formulas, MAX_PLANS)
                    || s.formulas
                        .iter()
                        .any(|&i| i as usize >= bank.catalog(n).len())
            })
        {
            return None;
        }
        Some(bank)
    }
    fn select(&self, x: &Example, q: &str, p: &str) -> Option<(usize, N)> {
        let n = x.numbers.len();
        let mut votes = BTreeMap::<usize, (u128, usize)>::new();
        let mut flags = [0u64; 1024];
        for &f in &x.features {
            flags[f as usize / 64] |= 1 << (f % 64);
        }
        for row in self.rows.iter().filter(|r| r.arity as usize == n) {
            let overlap = row
                .features
                .iter()
                .filter(|&&f| flags[f as usize / 64] & (1 << (f % 64)) != 0)
                .count();
            if overlap < 2 {
                continue;
            }
            // Integer Dice similarity. Deterministic ties, no floats.
            let weight = (100 * (2 * overlap) / (x.features.len() + row.features.len())) as u128;
            let share = weight.pow(9) / row.formulas.len() as u128;
            for &index in &row.formulas {
                let v = votes.entry(index as usize).or_default();
                v.0 += share;
                v.1 += 1;
            }
        }
        let mut best = None;
        let cues = self
            .ranker
            .as_ref()
            .map(|_| relations::Cues::new(q, p, &x.hits));
        let guard = cues
            .as_ref()
            .map(|_| relations::Constraints::new(q, p, &x.hits));
        for (id, (score, count)) in votes {
            if count < 2 || score == 0 {
                continue;
            }
            let f = &self.catalog(n)[id];
            if guard.as_ref().is_some_and(|g| !g.permits(f)) {
                continue;
            }
            let Some(v) = f.eval(&x.numbers) else {
                continue;
            };
            // This branch is trained only on nonnegative integral outcomes.
            if v <= N::ZERO || !v.whole() || v > N::int(999_999) {
                continue;
            }
            let score = if let (Some(model), Some(cues)) = (&self.ranker, &cues) {
                let trained = i128::from(model.score(cues, id, f, &x.numbers, v));
                // Integer log prior from the same supported-program vote as V1.
                trained + 1024 * i128::from(score.ilog2())
            } else {
                score as i128
            };
            if best.is_none_or(|(s, _, _)| score > s) {
                best = Some((score, id, v))
            }
        }
        best.map(|(_, id, v)| (id, v))
    }
    /// Explicit second stage for multi-step word problems only. A refusal
    /// from a closed arithmetic, conversion or controlled count query stands.
    pub fn predict(&self, sel: &Selector, q: &str, p: &str) -> (Option<Answer>, Option<String>) {
        let input = Reading::new(q, p);
        let prior = self.skill_prediction(sel, &input);
        if let Some(policy) = &self.constraint {
            if let Some((answer, trace)) =
                policy.predict(&input, prior.0.as_ref(), self.witness.as_ref())
            {
                return (Some(answer), Some(trace));
            }
        }
        prior
    }
    fn skill_prediction(
        &self,
        sel: &Selector,
        input: &Reading,
    ) -> (Option<Answer>, Option<String>) {
        let previous = self.parent_prediction(sel, input);
        if let Some((answer, program)) = self
            .skills
            .as_ref()
            .and_then(|m| m.predict(input, previous.0.as_ref()))
        {
            return (Some(answer), Some(program));
        }
        previous
    }
    fn parent_prediction(
        &self,
        sel: &Selector,
        input: &Reading,
    ) -> (Option<Answer>, Option<String>) {
        let (q, p) = input.sources();
        let rule = sel.predict_reading(input);
        if rule.is_some() && self.ranker.is_none() {
            return (rule, None);
        }

        if q.len() > 2048
            || p.len() > 16384
            || q.split_whitespace().count() < 4
            || p.split_whitespace().count() < 7
        {
            return (rule, None);
        }
        let qwords = input.question_tokens();
        if super::scores::request(qwords)
            || super::super::mentions::intent(qwords).is_some()
            || qwords.iter().any(|w| {
                matches!(
                    w.lower.as_str(),
                    "convert" | "convertir" | "convertis" | "calculate" | "solve" | "calcule"
                )
            })
        {
            return (rule, None);
        }
        let Some(x) = parsed_example(input) else {
            return (rule, None);
        };
        if self.ranker.is_some() {
            let route = match populations::route(qwords, &x.hits) {
                Route::Other => match rates::route(qwords, &x.hits) {
                    Route::Other => equations::inventory(qwords, &x.hits),
                    out => out,
                },
                out => out,
            };
            match route {
                Route::Other => (),
                Route::Refuse => return (None, None),
                Route::Solved(operator, value, program) => {
                    return (
                        Some(Answer {
                            text: value.render(),
                            operator,
                            evidence: x.evidence,
                        }),
                        Some(program),
                    )
                }
            }
            if let Some((operator, value, program)) = equations::solve(q, p, &x.hits) {
                return (
                    Some(Answer {
                        text: value.render(),
                        operator,
                        evidence: x.evidence,
                    }),
                    Some(program),
                );
            }
            // On longer narratives a generic fold can bind an amount
            // to the wrong role. Protect dedicated templates and short
            // statements, and retain the rule if there is no support.
            if let Some(a) = &rule {
                if !N::parse(&a.text, false).is_some_and(N::whole)
                    || p.split_whitespace().count() < 18
                    || !matches!(
                        a.operator,
                        "sum"
                            | "balance"
                            | "relative"
                            | "proportion"
                            | "share"
                            | "nested_shares"
                            | "split_sum"
                            | "product_chain"
                            | "product"
                    )
                {
                    return (rule, None);
                }
            }
        }
        let Some((i, value)) = self.select(&x, q, p) else {
            return (rule, None);
        };
        let program = &self.catalog(x.numbers.len())[i];
        (
            Some(Answer {
                text: value.render(),
                operator: if self.ranker.is_some() {
                    "relational_program"
                } else {
                    "inferred_program"
                },
                evidence: x.evidence,
            }),
            Some(program.describe()),
        )
    }
    pub fn evaluate(&self, sel: &Selector, data: &str) -> Result<ExtendedScore, &'static str> {
        self.inspect(sel, data, false, |_| {})
    }
    /// Post-hoc diagnostic only. Never pass an expected answer into selection.
    /// A matching expression is a numerical coincidence until independently verified.
    pub fn audit(
        &self,
        sel: &Selector,
        data: &str,
        observe: impl FnMut(Diagnostic),
    ) -> Result<ExtendedScore, &'static str> {
        self.inspect(sel, data, true, observe)
    }
    fn check_split(&self, sel: &Selector, data: &str) -> Result<(), &'static str> {
        let pin = Digest::of(data.as_bytes());
        if sel.training == pin
            || self.training == pin.to_hex()
            || self.skills.as_ref().is_some_and(|m| m.overlaps(data))
            || self.ranker.as_ref().is_some_and(|r| r.same_inputs(data))
        {
            return Err("same split");
        }
        Ok(())
    }

    /// Replay two immutable banks on identical questions. Neither side sees
    /// the label before predicting. A single lost case remains visible even
    /// if many other cases improved. This does not install either image.
    pub fn retention(
        &self,
        candidate: &Self,
        sel: &Selector,
        data: &str,
    ) -> Result<Retention, &'static str> {
        self.check_split(sel, data)?;
        candidate.check_split(sel, data)?;
        let mut report = Retention::default();
        for (index, line) in data.lines().enumerate() {
            if index >= CAP {
                return Err("evaluation cap");
            }
            let mut fields = line.split('\t');
            let (Some(q), Some(p), Some(y), None) =
                (fields.next(), fields.next(), fields.next(), fields.next())
            else {
                return Err("retention row");
            };
            if q.len() > 2048
                || p.len() > 16384
                || q.trim().is_empty()
                || p.trim().is_empty()
                || q.chars().chain(p.chars()).any(char::is_control)
            {
                return Err("retention content");
            }
            let (before, original) = self.predict(sel, q, p);
            let (after, proposed) = candidate.predict(sel, q, p);
            let refusal = y == "I don't know.";
            if !refusal && N::parse(y, false).is_none_or(|n| n.render() != y) {
                return Err("retention target");
            }
            let correct =
                |a: &Option<Answer>| a.as_ref().map_or(refusal, |r| !refusal && r.text == y);
            report.rows += 1;
            match (correct(&before), correct(&after)) {
                (true, true) => {
                    report.retained += 1;
                    if original != proposed {
                        report.program_changes.push(index);
                    }
                    if let (Some(a), Some(b)) = (&before, &after) {
                        if a.operator != b.operator {
                            report.operator_changes.push(index);
                        }
                        if a.evidence != b.evidence {
                            report.evidence_changes.push(index);
                        }
                    }
                }
                (false, true) => report.gains.push(index),
                (true, false) => report.losses.push(index),
                (false, false) => (),
            }
        }
        if report.rows == 0 {
            return Err("empty retention panel");
        }
        Ok(report)
    }
    fn inspect(
        &self,
        sel: &Selector,
        data: &str,
        trace: bool,
        mut observe: impl FnMut(Diagnostic),
    ) -> Result<ExtendedScore, &'static str> {
        self.check_split(sel, data)?;
        let mut score = ExtendedScore::default();
        for (index, line) in data.lines().enumerate() {
            if index >= CAP {
                return Err("evaluation cap");
            }
            let (q, rest) = line.split_once('\t').ok_or("question")?;
            let (p, label) = rest.split_once('\t').ok_or("passage")?;
            let (pred, formula) = self.predict(sel, q, p);
            let y = label.parse::<u32>().map_err(|_| "unsigned gold")?;
            let success = pred.as_ref().is_some_and(|a| a.text == y.to_string());
            score.rows += 1;
            score.emitted += usize::from(pred.is_some());
            score.exact += usize::from(success);
            if trace {
                let x = example(q, p);
                let mut hits = 0;
                let mut arity = None;
                if let Some(ref x) = x {
                    arity = Some(x.numbers.len());
                    let guard = self
                        .ranker
                        .as_ref()
                        .map(|_| relations::Constraints::new(q, p, &x.hits));
                    hits = self
                        .catalog(x.numbers.len())
                        .iter()
                        .filter(|f| guard.as_ref().is_none_or(|g| g.permits(f)))
                        .filter(|f| f.eval(&x.numbers) == Some(N::int(y.into())))
                        .count();
                }
                let category = if success {
                    "exact"
                } else if arity.is_none() {
                    "not_admitted"
                } else if hits == 0 {
                    "no_formula"
                } else {
                    "reachable_miss"
                };
                observe(Diagnostic {
                    index,
                    category,
                    arity,
                    matches: hits,
                    formula,
                    op: pred.map_or("abstain", |a| a.operator),
                });
            }
        }
        Ok(score)
    }
}

#[derive(Serialize, Debug)]
pub struct Diagnostic {
    pub index: usize,
    pub category: &'static str,
    pub arity: Option<usize>,
    pub matches: usize,
    pub formula: Option<String>,
    pub op: &'static str,
}

/// Indices in the pinned exam are zero-based. Protect both value and
/// cited sentences on previously correct rows, including expected refusals.
#[derive(Serialize, Debug, Default)]
pub struct Retention {
    pub rows: usize,
    pub retained: usize,
    pub gains: Vec<usize>,
    pub losses: Vec<usize>,
    pub evidence_changes: Vec<usize>,
    pub operator_changes: Vec<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub program_changes: Vec<usize>,
}
impl Retention {
    pub fn preserved(&self) -> bool {
        self.retained > 0
            && self.losses.is_empty()
            && self.evidence_changes.is_empty()
            && self.operator_changes.is_empty()
            && self.program_changes.is_empty()
    }
}
