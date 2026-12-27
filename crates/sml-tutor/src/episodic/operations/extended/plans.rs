//! Optional weak supervision for selecting multi-step programs. The catalog
//! is closed, versioned and generated without examples. No gold number,
//! text, example ID, per-operand value or executable code is stored.
use super::{
    ground, localized,
    number::N,
    scan::{self, Hit},
    text, Answer, Digest, ExtendedScore, Selector, BUDGET,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;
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
                    _ => format!("({y}*(1-{x}))"),
                }
            }
        }
    }
}
fn catalog(n: usize) -> Vec<Formula> {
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
    // Collapse duplicate arithmetic forms on two fixed probes before
    // training. This is a compression heuristic, not a proof of identity.
    let probes = [[2, 3, 5, 7, 11, 13], [17, 29, 43, 61, 97, 131]].map(|r| r.map(N::int));
    let mut seen = BTreeSet::new();
    out.retain(|f| seen.insert(probes.each_ref().map(|p| f.eval(p))));
    out
}
static PROGRAMS: LazyLock<Vec<Vec<Formula>>> =
    LazyLock::new(|| (0..=MAX_HITS).map(catalog).collect());

struct Example {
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
    if q.trim().is_empty()
        || p.trim().is_empty()
        || q.len() > 2048
        || p.len() > 16384
        || q.chars().chain(p.chars()).any(char::is_control)
    {
        return None;
    }
    let spans = text::sentences(p);
    let mut hits = Vec::new();
    let fr = localized(&q.to_lowercase());
    for (i, &(lo, hi)) in spans.iter().enumerate() {
        scan::scan(&p[lo..hi], Some(i), fr, &mut hits)?
    }
    if hits.is_empty() {
        return None;
    }
    scan::scan(q, None, fr, &mut hits)?;
    let query = text::tokenize(q);
    if !(2..=MAX_HITS).contains(&hits.len())
        || query.len() < 4
        || !ground::supported(&query, p, &hits, &spans)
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
    let explicit_rate = query.iter().any(relation) || text::tokenize(p).iter().any(relation);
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
        features: features(&query, &hits),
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
}

impl PlanBank {
    /// Weak supervision uses only the supplied training split. Ambiguous
    /// observations split their vote across all consistent formulas.
    pub fn fit(data: &str) -> Result<Self, &'static str> {
        let mut rows = Vec::new();
        for (i, line) in data.lines().enumerate() {
            if i >= CAP {
                return Err("training cap");
            }
            let (q, p, y) = super::super::row(line)?;
            let Some(x) = example(q, p) else { continue };
            let n = x.numbers.len();
            let candidates = PROGRAMS[n]
                .iter()
                .enumerate()
                .filter(|(_, f)| f.eval(&x.numbers) == Some(N::int(y.into())))
                .map(|(i, _)| i as u16)
                .take(MAX_PLANS + 1)
                .collect::<Vec<_>>();
            if !candidates.is_empty() && candidates.len() <= MAX_PLANS && !x.features.is_empty() {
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
            version: "SMLPLAN01".into(),
            training: Digest::of(data.as_bytes()).to_hex(),
            rows,
        })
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
        let bank: Self = serde_json::from_slice(bytes).ok()?;
        fn valid<T: Ord>(v: &[T], max: usize) -> bool {
            !v.is_empty() && v.len() <= max && v.windows(2).all(|p| p[0] < p[1])
        }
        if bank.version != "SMLPLAN01"
            || bank.rows.is_empty()
            || bank.rows.len() > CAP
            || Digest::from_hex(&bank.training)? == Digest::ZERO
            || bank.rows.iter().any(|s| {
                let n = s.arity as usize;
                !(2..=MAX_HITS).contains(&n)
                    || !valid(&s.features, FEATURES)
                    || !valid(&s.formulas, MAX_PLANS)
                    || s.formulas.iter().any(|&i| i as usize >= PROGRAMS[n].len())
            })
        {
            return None;
        }
        Some(bank)
    }
    fn select(&self, x: &Example) -> Option<(usize, N)> {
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
        for (id, (score, count)) in votes {
            if count < 2 || score == 0 {
                continue;
            }
            let Some(v) = PROGRAMS[n][id].eval(&x.numbers) else {
                continue;
            };
            // This branch is trained only on nonnegative integral outcomes.
            if v <= N::ZERO || !v.whole() || v > N::int(999_999) {
                continue;
            }
            if best.is_none_or(|(s, _, _)| score > s) {
                best = Some((score, id, v))
            }
        }
        best.map(|(_, id, v)| (id, v))
    }
    /// Explicit second stage for multi-step word problems only. A refusal
    /// from a closed arithmetic, conversion or controlled count query stands.
    pub fn predict(&self, sel: &Selector, q: &str, p: &str) -> (Option<Answer>, Option<String>) {
        if let Some(a) = sel.predict_extended(q, p) {
            return (Some(a), None);
        }
        let infer = || {
            if q.len() > 2048
                || p.len() > 16384
                || q.split_whitespace().count() < 4
                || p.split_whitespace().count() < 7
            {
                return None;
            }
            let qwords = text::tokenize(q);
            if super::super::mentions::intent(&qwords).is_some()
                || qwords.iter().any(|w| {
                    matches!(
                        w.lower.as_str(),
                        "convert" | "convertir" | "convertis" | "calculate" | "solve" | "calcule"
                    )
                })
            {
                return None;
            }
            let x = example(q, p)?;
            let (i, value) = self.select(&x)?;
            let program = &PROGRAMS[x.numbers.len()][i];
            Some((
                Answer {
                    text: value.render(),
                    operator: "inferred_program",
                    evidence: x.evidence,
                },
                program.describe(),
            ))
        };
        match infer() {
            Some((a, e)) => (Some(a), Some(e)),
            None => (None, None),
        }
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
    fn inspect(
        &self,
        sel: &Selector,
        data: &str,
        trace: bool,
        mut observe: impl FnMut(Diagnostic),
    ) -> Result<ExtendedScore, &'static str> {
        let pin = Digest::of(data.as_bytes());
        if sel.training == pin || self.training == pin.to_hex() {
            return Err("same split");
        }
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
                    hits = PROGRAMS[x.numbers.len()]
                        .iter()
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
