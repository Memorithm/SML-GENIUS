//! Optional structured ranker. Learn common operand roles and the
//! operation connecting two quantities, not a separate classifier for
//! each wording or each complete expression.
use super::{example, semantics, text, Formula, Hit, Support, MAX_HITS, N, RELATIONS};
use serde::{Deserialize, Serialize};

pub(super) fn expand(out: &mut Vec<Formula>, t: &[Formula]) {
    // Additional two-person comparisons, inverse changes and nested
    // transformations. Retain the original budget for long expressions.
    for (i, x) in t.iter().enumerate() {
        for (j, y) in t.iter().enumerate() {
            if i == j {
                continue;
            }
            match t.len() {
                2 => {
                    for op in 10..=16 {
                        out.push(Formula::binary(op, x, y))
                    }
                }
                3 => {
                    let z = &t[3 - i - j];
                    for op in 10..=16 {
                        let pair = Formula::binary(op, x, y);
                        for outer in 0..6 {
                            out.push(Formula::binary(outer, &pair, z));
                            out.push(Formula::binary(op, &Formula::binary(outer, x, y), z));
                        }
                    }
                }
                4 if i < j => {
                    let rest = t
                        .iter()
                        .enumerate()
                        .filter(|(k, _)| *k != i && *k != j)
                        .map(|(_, f)| f)
                        .collect::<Vec<_>>();
                    for op in 6..10 {
                        let pair = Formula::binary(op, x, y);
                        for outer in 0..6 {
                            for inner in [0, 1, 2, 3, 4, 5, 6, 7, 8, 9] {
                                out.push(Formula::binary(
                                    outer,
                                    &pair,
                                    &Formula::binary(inner, rest[0], rest[1]),
                                ));
                            }
                        }
                    }
                }
                _ => (),
            }
        }
    }
}

// Guard reused bases and unit offsets. A bare count or date does not
// license a factor (1 +/- n), halving or doubling a total.
pub(super) struct Constraints {
    factors: Vec<bool>,
    comparison: bool,
    split: bool,
}
impl Constraints {
    pub(super) fn new(q: &str, p: &str, hits: &[Hit]) -> Self {
        let terms = [text::tokenize(q), text::tokenize(p)].concat();
        let any = |words: &[&str]| terms.iter().any(|t| words.contains(&t.lower.as_str()));
        let factors = hits.iter().map(|h| h.ratio || h.multiplier).collect();
        Self {
            factors,
            comparison: any(&[
                "more",
                "less",
                "fewer",
                "than",
                "extra",
                "additional",
                "older",
                "younger",
                "difference",
                "longer",
                "shorter",
                "plus",
                "moins",
                "écart",
                "différence",
            ]),
            split: any(&[
                "average", "mean", "equal", "equally", "both", "together", "half", "moyenne",
                "ensemble", "moitié",
            ]),
        }
    }

    fn factor(&self, f: &Formula) -> bool {
        match f {
            Formula::Term(i) => self.factors[*i],
            Formula::Pair(0..=5, x, y) => self.factor(x) && self.factor(y),
            _ => false,
        }
    }

    pub(super) fn permits(&self, f: &Formula) -> bool {
        let Formula::Pair(op, x, y) = f else {
            return true;
        };
        let allowed = match op {
            6 | 7 | 12 | 13 | 16 => self.factor(y),
            8 | 9 => self.factor(x),
            10 | 11 => self.comparison,
            14 | 15 => self.comparison || self.split,
            _ => true,
        };
        allowed && self.permits(x) && self.permits(y)
    }
}

fn category(word: &str) -> Option<&'static str> {
    Some(match word {
        "extra" | "additional" | "another" | "plus" | "more" | "supplémentaires" => "more",
        "fewer" | "less" | "shorter" | "moins" => "fewer",
        "ago" | "before" | "earlier" | "originally" | "original" | "initial" | "initially"
        | "start" | "avant" => "before",
        "later" | "after" | "now" | "today" | "après" | "actuellement" => "after",
        "need" | "needs" | "needed" | "required" | "enough" | "must" | "faut" => "goal",
        "half" | "quarter" | "moitié" | "third" | "quart" => "fraction",
        "buy" | "purchase" | "purchased" | "acheté" | "achète" => "buy",
        "save" | "saves" | "saved" | "savings" | "économise" => "save",
        "make" | "made" | "makes" | "earn" | "earned" | "earns" | "gagne" => "earn",
        "sell" | "sells" | "sold" | "vend" => "sell",
        "profit" | "loss" | "net" | "bénéfice" | "change" | "différence" => "difference",
        "paid" | "pay" | "pays" | "spend" | "spends" | "spent" | "charge" | "dépense" => "spend",
        "rest" | "remains" | "other" | "remainder" | "reste" => "remainder",
        "gives" | "loses" | "eats" | "removed" | "donates" | "uses" | "away" | "leaves" | "off"
        | "perd" => "out",
        "gets" | "found" | "received" | "got" | "adds" | "gained" | "receives" | "reçoit" => "in",
        "both" | "tout" | "tous" => "together",
        "old" | "age" | "aged" | "âge" => "age",
        "long" | "far" | "distance" | "speed" | "vitesse" => "distance",
        "many" | "combien" => "count",
        "much" | "amount" | "montant" => "amount",
        "percentage" | "pourcentage" => "percentage",
        "mean" | "average" | "moyenne" => "average",
        "as" | "autant" => "as",
        "for" | "pour" => "for",
        "of" | "de" | "des" | "du" => "of",
        "first" | "premier" => "first",
        "second" | "deuxième" => "second",
        _ => semantics(word)?,
    })
}

fn code(slot: usize, word: &str) -> u16 {
    super::feature(slot, word)
}
fn unique(v: &mut Vec<u16>) {
    v.sort_unstable();
    v.dedup();
}
fn kind(h: &Hit) -> &'static str {
    if h.ratio {
        "ratio"
    } else if let Some(u) = h.unit {
        if u.money() {
            "money"
        } else {
            u.kind
        }
    } else {
        "count"
    }
}

pub(super) struct Cues {
    global: Vec<u16>,
    local: Vec<Vec<u16>>,
    pairs: Vec<Vec<u16>>,
}

impl Cues {
    pub(super) fn new(q: &str, p: &str, hits: &[Hit]) -> Self {
        let query = text::tokenize(q);
        let mut global = vec![0];
        for (s, tokens) in [(1, &query), (2, &text::tokenize(p))] {
            for c in tokens.iter().filter_map(|t| category(&t.lower)) {
                global.push(code(s, c));
            }
        }
        let mut local = Vec::new();
        let mut pairs = vec![vec![]; MAX_HITS * MAX_HITS];
        for (i, h) in hits.iter().enumerate() {
            let mut cues = vec![code(3, kind(h)), i as u16];
            global.push(code(4, kind(h)));
            for (j, flag) in [
                h.sid.is_none(),
                h.spelled,
                h.percent,
                h.n < N::ONE,
                h.n == N::ONE,
                !h.n.whole(),
                i + 1 == hits.len(),
                !h.noun.is_empty() && query.iter().any(|w| w.lemma == h.noun),
                hits.iter().all(|other| h.n >= other.n),
                hits.iter().all(|other| h.n <= other.n),
                h.unit.is_some_and(|u| {
                    query
                        .iter()
                        .any(|w| super::super::units::Unit::from(&w.lower) == Some(u))
                }),
                h.before.split_whitespace().any(|w| w == "each")
                    || h.after
                        .split_whitespace()
                        .any(|w| matches!(w, "each" | "per")),
                h.multiplier,
            ]
            .into_iter()
            .enumerate()
            {
                if flag {
                    cues.push(10 + j as u16);
                }
            }
            for (side, words) in [
                h.before.split_whitespace().rev().collect::<Vec<_>>(),
                h.after.split_whitespace().collect(),
            ]
            .iter()
            .enumerate()
            {
                for (idx, w) in words.iter().take(4).enumerate() {
                    if w.starts_with(|c: char| c.is_ascii_digit()) {
                        break;
                    }
                    if let Some(c) = category(w) {
                        cues.push(code(5 + side, c));
                        if idx == 0 {
                            cues.push(code(7 + side, c));
                        }
                    }
                }
            }
            unique(&mut cues);
            local.push(cues);
            for (j, k) in hits[..i].iter().enumerate() {
                let pair = &mut pairs[j * MAX_HITS + i];
                pair.push(code(9, kind(k)) ^ code(10, kind(h)).rotate_left(5));
                for (idx, yes) in [
                    !h.noun.is_empty() && h.noun == k.noun,
                    h.sid == k.sid,
                    h.n == k.n,
                    h.n < k.n,
                    h.unit.is_some() && h.unit == k.unit,
                    i == j + 1,
                    h.sid.is_none(),
                    k.sid.is_none(),
                    h.n.max(k.n).div(h.n.min(k.n)).is_some_and(N::whole),
                    h.before
                        .split_whitespace()
                        .any(|w| text::lemma(w) == k.noun),
                    k.after
                        .split_whitespace()
                        .skip(1)
                        .any(|w| text::lemma(w) == h.noun),
                ]
                .into_iter()
                .enumerate()
                {
                    if yes {
                        pair.push(idx as u16);
                    }
                }
            }
        }
        unique(&mut global);
        Self {
            global,
            local,
            pairs,
        }
    }
}

// Hash only closed-vocabulary codes and structural relationships.
fn key(group: u32, value: u16) -> u16 {
    let x = (group << 16) | u32::from(value);
    ((x ^ (x >> 13)).wrapping_mul(0x9e3779b9) >> 16) as u16
}
fn add(features: &mut Vec<u16>, slot: u32, cues: &[u16]) {
    features.extend(cues.iter().map(|&v| key(slot, v)));
}

fn visit(f: &Formula, c: &Cues, values: &[N], v: &mut Vec<u16>, root: bool) -> u32 {
    let (op, l, r) = match f {
        Formula::Term(i) => return 1 << i,
        Formula::Pair(op, l, r) => (op, l, r),
    };
    let (a, b) = (visit(l, c, values, v, false), visit(r, c, values, v, false));
    let op = u32::from(*op);
    // Give each leaf its immediate argument role. For every unordered
    // pair of leaves, only their lowest common ancestor separates the
    // two masks. Retain the orientation of subtraction and division.
    let (left, right) = match op {
        0 | 1 => (op, op),
        2..=5 => (op, op ^ 1),
        6..=9 => (op, if op < 8 { op + 2 } else { op - 2 }),
        _ => (op, op + 10),
    };
    if root {
        add(v, 100 + op, &c.global);
    } else if let Some(n) = f.eval(values) {
        if n <= N::ZERO {
            v.push(key(1, 1));
        }
        if !n.whole() {
            v.push(key(1, 2));
        }
        if n == N::ONE {
            v.push(key(1, 3));
        }
    }
    v.push(key(2, op as u16));
    for (mask, role) in [(a, left), (b, right)] {
        if mask.is_power_of_two() {
            let i = mask.trailing_zeros() as usize;
            add(v, 200 + role, &c.local[i]);
            v.push(key(300 + role, i as u16 + if root { 10 } else { 0 }));
        }
    }
    for i in 0..values.len() {
        if a & (1 << i) == 0 {
            continue;
        }
        for j in 0..values.len() {
            if b & (1 << j) == 0 {
                continue;
            }
            let rel = if i < j { left } else { right };
            let pair = &c.pairs[i.min(j) * MAX_HITS + i.max(j)];
            add(v, 400 + rel, pair);
        }
    }
    a | b
}

fn describe(c: &Cues, id: usize, f: &Formula, numbers: &[N], value: N) -> Vec<u16> {
    let mut v = Vec::with_capacity(150);
    visit(f, c, numbers, &mut v, true);
    v.push(key(500 + numbers.len() as u32, id as u16));
    for (i, flag) in [
        value == N::ONE,
        numbers.contains(&value),
        numbers.iter().all(|n| value > *n),
        numbers.iter().all(|n| value < *n),
        value > N::int(100),
        value > N::int(1000),
        value > N::int(10000),
        value.div(N::int(10)).is_some_and(N::whole),
    ]
    .into_iter()
    .enumerate()
    {
        if flag {
            v.push(key(3, i as u16));
        }
    }
    v
}

const DIM: usize = 1 << 16;
const FEATURE_BUDGET: usize = 64 << 20;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Ranker {
    weights: Vec<i16>,
    inputs: String,
}
struct Candidate {
    success: bool,
    features: Vec<u16>,
}
fn dot(w: &[i16], features: &[u16]) -> i64 {
    features.iter().map(|&i| i64::from(w[i as usize])).sum()
}

impl Ranker {
    // Keep an order-independent split digest even when removing corrections
    // or changing labels. This does not detect partial overlap between sets.
    fn inputs(data: &str) -> String {
        let mut pairs = data
            .lines()
            .take(super::CAP + 1)
            .map(|row| {
                let mut fields = row.match_indices('\t');
                let end = fields.nth(1).map_or(row.len(), |(i, _)| i);
                super::Digest::of(&row.as_bytes()[..end]).to_hex()
            })
            .collect::<Vec<_>>();
        pairs.sort_unstable();
        super::Digest::of(pairs.concat().as_bytes()).to_hex()
    }
    pub(super) fn same_inputs(&self, data: &str) -> bool {
        self.inputs == Self::inputs(data)
    }
    pub(super) fn valid(&self) -> bool {
        self.weights.len() == DIM
            && super::Digest::from_hex(&self.inputs)
                .is_some_and(|pin| pin != super::Digest::ZERO && pin.to_hex() == self.inputs)
    }
    pub(super) fn score(&self, c: &Cues, id: usize, f: &Formula, x: &[N], v: N) -> i64 {
        dot(&self.weights, &describe(c, id, f, x, v))
    }
    pub(super) fn fit(
        rows: &[Support],
        lessons: Vec<(&str, &str)>,
        data: &str,
    ) -> Result<Self, &'static str> {
        let mut frequency = RELATIONS
            .iter()
            .map(|catalog| vec![0usize; catalog.len()])
            .collect::<Vec<_>>();
        for row in rows {
            for &id in &row.formulas {
                frequency[row.arity as usize][id as usize] += 1;
            }
        }
        let mut budget = FEATURE_BUDGET;
        let mut training = Vec::new();
        for (row, (q, p)) in rows.iter().zip(lessons) {
            let x = example(q, p).ok_or("training example")?;
            let n = x.numbers.len();
            let c = Cues::new(q, p, &x.hits);
            let guard = Constraints::new(q, p, &x.hits);
            let mut list = Vec::new();
            for (id, f) in RELATIONS[n].iter().enumerate() {
                if frequency[n][id] < 2 || !guard.permits(f) {
                    continue;
                }
                let Some(v) = f.eval(&x.numbers) else {
                    continue;
                };
                if v <= N::ZERO || !v.whole() || v > N::int(999_999) {
                    continue;
                }
                let features = describe(&c, id, f, &x.numbers, v);
                budget = budget
                    .checked_sub(features.capacity())
                    .ok_or("relation training budget")?;
                list.push(Candidate {
                    success: row.formulas.contains(&(id as u16)),
                    features,
                });
            }
            if list.iter().any(|r| r.success) && list.iter().any(|r| !r.success) {
                training.push(list);
            }
        }
        if training.is_empty() {
            return Err("no contrasting programs");
        }
        Ok(Self {
            weights: Self::learn(&training),
            inputs: Self::inputs(data),
        })
    }

    // Latent structured perceptron. Reinforce only the highest-scoring
    // consistent program against the strongest inconsistent competitor.
    fn learn(training: &[Vec<Candidate>]) -> Vec<i16> {
        let mut w = vec![0i16; DIM];
        let mut sum = vec![0i64; DIM];
        let mut last = vec![0i64; DIM];
        let mut step = 0;
        let mut order = (0..training.len()).collect::<Vec<_>>();
        let mut seed = 23u32;
        for _ in 0..12 {
            for i in (1..order.len()).rev() {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                order.swap(i, seed as usize % (i + 1));
            }
            for &i in &order {
                step += 1;
                let mut top = [(i64::MIN, &[][..]); 2];
                for candidate in &training[i] {
                    let score = dot(&w, &candidate.features);
                    let best = &mut top[usize::from(candidate.success)];
                    if score > best.0 {
                        *best = (score, candidate.features.as_slice());
                    }
                }
                let [(bad, negative), (good, positive)] = top;
                if good - bad >= 128 {
                    continue;
                }
                for (features, delta) in [(positive, 1), (negative, -1)] {
                    for &index in features {
                        let j = index as usize;
                        sum[j] += (step - last[j]) * i64::from(w[j]);
                        last[j] = step;
                        w[j] = w[j].saturating_add(delta);
                    }
                }
            }
        }
        for j in 0..DIM {
            sum[j] += (step - last[j]) * i64::from(w[j]);
            w[j] = (sum[j] * 64 / step).clamp(i16::MIN.into(), i16::MAX.into()) as i16;
        }
        w
    }
}
