//! Experimental recurrent NLI bridge: exact source custody is separate from
//! Boolean evidence predicates, vote proposals and independently checked proofs.
//! The learned proposal bank is a quantized sparse binary-feature readout, NOT
//! a certificate of entailment and NOT a new POSIT checkpoint.
use super::{Inference, Prediction};
use crate::posit::coupled::Mode;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::Arc;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Occurrence {
    pub start: usize,
    pub end: usize,
    pub normalized: String,
    pub word: bool,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Source {
    raw: Arc<str>,
    tokens: Vec<Occurrence>,
}
impl Source {
    pub fn new(raw: &str) -> Self {
        let mut tokens = Vec::new();
        let mut begin = None;
        let mut word = false;
        for (i, c) in raw.char_indices() {
            if c.is_alphanumeric() {
                if begin.is_none() {
                    begin = Some(i);
                    word = true;
                }
            } else {
                if let Some(start) = begin.take() {
                    tokens.push(Occurrence {
                        start,
                        end: i,
                        normalized: raw[start..i].to_lowercase(),
                        word,
                    });
                }
                // Punctuation is retained as an occurrence. Whitespace remains
                // in the immutable source rather than becoming an inferred word.
                if !c.is_whitespace() {
                    tokens.push(Occurrence {
                        start: i,
                        end: i + c.len_utf8(),
                        normalized: c.to_string(),
                        word: false,
                    });
                }
            }
        }
        if let Some(start) = begin {
            tokens.push(Occurrence {
                start,
                end: raw.len(),
                normalized: raw[start..].to_lowercase(),
                word,
            });
        }
        Self {
            raw: Arc::from(raw),
            tokens,
        }
    }
    pub fn raw(&self) -> &str {
        &self.raw
    }
    pub fn occurrences(&self) -> &[Occurrence] {
        &self.tokens
    }
    pub fn text(&self, o: &Occurrence) -> Option<&str> {
        self.raw.get(o.start..o.end)
    }
    fn words(&self) -> Vec<&str> {
        self.tokens
            .iter()
            .filter(|x| x.word)
            .map(|x| x.normalized.as_str())
            .collect()
    }
    pub fn intact(&self) -> bool {
        self.tokens.iter().all(|x| {
            x.start < x.end
                && self
                    .text(x)
                    .is_some_and(|s| s.to_lowercase() == x.normalized)
        }) && self.tokens.windows(2).all(|p| p[0].end <= p[1].start)
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Ledger {
    pub premise: Source,
    pub hypothesis: Source,
}
impl Ledger {
    pub fn new(p: &str, h: &str) -> Self {
        Self {
            premise: Source::new(p),
            hypothesis: Source::new(h),
        }
    }
    pub fn intact(&self) -> bool {
        self.premise.intact() && self.hypothesis.intact()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum View {
    Hypothesis,
    Relations,
}
#[derive(Clone, Debug, Default)]
pub struct Views {
    pub hypothesis: BTreeSet<String>,
    pub relations: BTreeSet<String>,
}
fn key(parts: &[&str]) -> String {
    // Length-framed exact identities. No coordinates derived from a hash.
    let mut s = String::new();
    for p in parts {
        s.push_str(&p.len().to_string());
        s.push(':');
        s.push_str(p);
    }
    s
}
fn add(set: &mut BTreeSet<String>, parts: &[&str]) {
    set.insert(key(parts));
}
fn lcs(a: &[&str], b: &[&str]) -> usize {
    let (a, b) = if a.len() < b.len() { (b, a) } else { (a, b) };
    let mut row = vec![0; b.len() + 1];
    for x in a {
        let mut previous = 0;
        for (i, y) in b.iter().enumerate() {
            let old = row[i + 1];
            row[i + 1] = if x == y {
                previous + 1
            } else {
                row[i + 1].max(row[i])
            };
            previous = old;
        }
    }
    row[b.len()]
}
fn role_word(x: &str) -> bool {
    matches!(
        x,
        "before"
            | "after"
            | "from"
            | "to"
            | "than"
            | "because"
            | "caused"
            | "cause"
            | "gives"
            | "gave"
            | "receives"
            | "received"
            | "owns"
            | "has"
            | "have"
            | "with"
            | "without"
            | "not"
            | "no"
            | "never"
            | "all"
            | "every"
            | "some"
            | "only"
            | "none"
            | "exactly"
            | "avant"
            | "après"
            | "pas"
            | "aucun"
            | "chaque"
            | "tout"
    )
}
fn numeric(x: &str) -> bool {
    x.chars().all(|c| c.is_ascii_digit())
        || matches!(
            x,
            "zero"
                | "one"
                | "two"
                | "three"
                | "four"
                | "five"
                | "six"
                | "seven"
                | "eight"
                | "nine"
                | "ten"
                | "half"
                | "double"
                | "twice"
        )
}
impl Views {
    /// Boolean predicates. Exact text identity is retained in Ledger, not a
    /// train-time table of complete texts. These are proposals, not proofs.
    pub fn from_ledger(src: &Ledger, baseline: &Prediction) -> Self {
        let p = src.premise.words();
        let h = src.hypothesis.words();
        let ps: BTreeSet<_> = p.iter().copied().collect();
        let hs: BTreeSet<_> = h.iter().copied().collect();
        let pb: BTreeSet<_> = p.windows(2).map(|w| (w[0], w[1])).collect();
        let mut v = Self::default();
        for x in &h {
            add(&mut v.hypothesis, &["hw", x]);
        }
        for q in h.windows(2) {
            add(&mut v.hypothesis, &["hb", q[0], q[1]]);
        }
        if let Some(x) = h.first() {
            add(&mut v.hypothesis, &["first", x]);
        }
        if let Some(x) = h.last() {
            add(&mut v.hypothesis, &["last", x]);
        }
        add(&mut v.hypothesis, &["hlen", &h.len().to_string()]);
        for x in &h {
            add(
                &mut v.relations,
                &[
                    if ps.contains(x) {
                        "h_shared"
                    } else {
                        "h_missing"
                    },
                    x,
                ],
            );
        }
        for x in &p {
            if !hs.contains(x) {
                add(&mut v.relations, &["p_exclusive", x]);
            }
        }
        for q in h.windows(2) {
            add(
                &mut v.relations,
                &[
                    if pb.contains(&(q[0], q[1])) {
                        "h_adjacent"
                    } else {
                        "h_nonadjacent"
                    },
                    q[0],
                    q[1],
                ],
            );
            if pb.contains(&(q[1], q[0])) {
                add(&mut v.relations, &["inverse_pair", q[0], q[1]]);
            }
        }
        let shared = h.iter().filter(|w| ps.contains(**w)).count();
        let ordered = lcs(&p, &h);
        for (n, x) in [
            ("p_len", p.len()),
            ("h_len", h.len()),
            ("shared", shared),
            ("ordered", ordered),
            ("h_missing_count", h.len() - shared),
            ("order_gap", shared.saturating_sub(ordered)),
            (
                "p_exclusive_count",
                p.iter().filter(|w| !hs.contains(**w)).count(),
            ),
        ] {
            add(&mut v.relations, &[n, &x.to_string()]);
        }
        add(&mut v.relations, &["order_exact", &(p == h).to_string()]);
        for (label, words) in [("premise", &p), ("hypothesis", &h)] {
            // Ordered contexts, with all source occurrences retained. Context
            // predicates are evidence for routing; they never claim role truth.
            for (i, w) in words.iter().enumerate() {
                if role_word(w) || numeric(w) {
                    let left = i
                        .checked_sub(1)
                        .and_then(|j| words.get(j))
                        .copied()
                        .unwrap_or("^");
                    let right = words.get(i + 1).copied().unwrap_or("$");
                    add(&mut v.relations, &[label, "anchor", w]);
                    add(&mut v.relations, &[label, "anchor_left", left, w]);
                    add(&mut v.relations, &[label, "anchor_right", w, right]);
                    add(&mut v.relations, &[label, "anchor_frame", left, w, right]);
                }
            }
        }
        // Aligned differences between exact common leading/trailing tokens:
        // learn candidate substitutions without storing a complete source row.
        let pre = p.iter().zip(&h).take_while(|(a, b)| a == b).count();
        let tail = p[pre..]
            .iter()
            .rev()
            .zip(h[pre..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        let pm = &p[pre..p.len() - tail];
        let hm = &h[pre..h.len() - tail];
        if pm.len() == hm.len() {
            for (a, b) in pm.iter().zip(hm) {
                if a != b {
                    add(&mut v.relations, &["aligned_change", a, b]);
                }
            }
        }
        let pn = p.iter().filter(|x| numeric(x)).collect::<Vec<_>>();
        let hn = h.iter().filter(|x| numeric(x)).collect::<Vec<_>>();
        add(
            &mut v.relations,
            &["quantity_sequence_equal", &(pn == hn).to_string()],
        );
        add(
            &mut v.relations,
            &["a26_class", &baseline.class.to_string()],
        );
        let max = *baseline.scores.iter().max().unwrap_or(&0);
        add(
            &mut v.relations,
            &[
                "a26_tie",
                &baseline
                    .scores
                    .iter()
                    .filter(|&&a| a == max)
                    .count()
                    .to_string(),
            ],
        );
        add(&mut v.relations, &["a26_zero", &(max == 0).to_string()]);
        for a in 0..3 {
            for b in a + 1..3 {
                add(
                    &mut v.relations,
                    &[
                        "a26_order",
                        &a.to_string(),
                        &b.to_string(),
                        match baseline.scores[a].cmp(&baseline.scores[b]) {
                            std::cmp::Ordering::Less => "<",
                            std::cmp::Ordering::Equal => "=",
                            std::cmp::Ordering::Greater => ">",
                        },
                    ],
                );
            }
        }
        v
    }
}
/// Exact fixed-point log2 without floating weights or arbitrary score thresholds.
/// Twenty fractional bits are numerical precision, not capacity or depth.
fn log2_q20(n: u64) -> i64 {
    assert!(n > 0);
    let k = 63 - n.leading_zeros();
    let mut x = (n as u128) << (63 - k);
    let mut f = 0u32;
    for _ in 0..20 {
        x = (x * x) >> 63;
        f <<= 1;
        if x >= 1u128 << 64 {
            x >>= 1;
            f |= 1;
        }
    }
    ((k as i64) << 20) + i64::from(f)
}
type Counts = HashMap<String, [u64; 3]>;
#[derive(Default)]
pub struct SemanticTutor {
    counts: [u64; 3],
    hypothesis: Counts,
    relations: Counts,
}
impl SemanticTutor {
    pub fn teach(
        &mut self,
        src: &Ledger,
        base: &Prediction,
        label: u8,
    ) -> Result<(), &'static str> {
        if label > 2 || !src.intact() {
            return Err("invalid training row");
        }
        let views = Views::from_ledger(src, base);
        let class = label as usize;
        self.counts[class] = self.counts[class]
            .checked_add(1)
            .ok_or("training overflow")?;
        for (table, features) in [
            (&mut self.hypothesis, views.hypothesis),
            (&mut self.relations, views.relations),
        ] {
            for f in features {
                let c = &mut table.entry(f).or_default()[class];
                *c = c.checked_add(1).ok_or("feature overflow")?;
            }
        }
        Ok(())
    }
    pub fn freeze(self) -> Result<RuleBank, &'static str> {
        if self.counts.contains(&0) {
            return Err("missing class");
        }
        // Presence likelihoods use Laplace smoothing; the exact text and
        // validation labels never enter this coefficient lookup.
        let convert = |table: Counts| -> Result<BTreeMap<String, [i64; 3]>, &'static str> {
            table
                .into_iter()
                .map(|(key, n)| {
                    let mut score = [0; 3];
                    for c in 0..3 {
                        if n[c] > self.counts[c] {
                            return Err("invalid count");
                        }
                        score[c] = log2_q20(n[c] + 1) - log2_q20(self.counts[c] + 2);
                    }
                    Ok((key, score))
                })
                .collect()
        };
        let total = self.counts.iter().sum::<u64>();
        let prior = self.counts.map(|x| log2_q20(x + 1) - log2_q20(total + 3));
        Ok(RuleBank {
            counts: self.counts,
            prior,
            hypothesis: convert(self.hypothesis)?,
            relations: convert(self.relations)?,
        })
    }
}
#[derive(Clone, Debug)]
pub struct RuleBank {
    counts: [u64; 3],
    prior: [i64; 3],
    hypothesis: BTreeMap<String, [i64; 3]>,
    relations: BTreeMap<String, [i64; 3]>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Proposal {
    pub scores: [i64; 3],
    pub class: Option<u8>,
    pub predicates: usize,
}
fn unique(scores: [i64; 3], n: usize) -> Proposal {
    let max = *scores.iter().max().unwrap();
    let top: Vec<_> = (0..3).filter(|&i| scores[i] == max).collect();
    Proposal {
        scores,
        class: if n > 0 && top.len() == 1 {
            Some(top[0] as u8)
        } else {
            None
        },
        predicates: n,
    }
}
impl RuleBank {
    pub fn counts(&self) -> [u64; 3] {
        self.counts
    }
    pub fn sizes(&self) -> [usize; 2] {
        [self.hypothesis.len(), self.relations.len()]
    }
    fn score(&self, views: &Views, h: bool, r: bool) -> Proposal {
        let mut s = self.prior;
        let mut n = 0;
        for (on, bank, features) in [
            (h, &self.hypothesis, &views.hypothesis),
            (r, &self.relations, &views.relations),
        ] {
            if on {
                for f in features {
                    if let Some(w) = bank.get(f) {
                        n += 1;
                        for c in 0..3 {
                            s[c] = s[c].checked_add(w[c]).expect("score overflow");
                        }
                    }
                }
            }
        }
        unique(s, n)
    }
    pub fn hypothesis_only(&self, v: &Views) -> Proposal {
        self.score(v, true, false)
    }
    pub fn relation_only(&self, v: &Views) -> Proposal {
        self.score(v, false, true)
    }
    pub fn full(&self, v: &Views) -> Proposal {
        self.score(v, true, true)
    }
    /// Canonical immutable checkpoint, sorted by exact feature identity.
    pub fn checkpoint(&self) -> Vec<u8> {
        let mut b = b"SMNLI-R2-BINARY-PREDICATES-V1\0".to_vec();
        for x in self.counts {
            b.extend(x.to_le_bytes());
        }
        for x in self.prior {
            b.extend(x.to_le_bytes());
        }
        for bank in [&self.hypothesis, &self.relations] {
            b.extend((bank.len() as u64).to_le_bytes());
            for (k, v) in bank {
                b.extend((k.len() as u64).to_le_bytes());
                b.extend(k.as_bytes());
                for x in v {
                    b.extend(x.to_le_bytes());
                }
            }
        }
        b
    }
    pub fn restore(bytes: &[u8]) -> Result<Self, &'static str> {
        let mut p = bytes
            .strip_prefix(b"SMNLI-R2-BINARY-PREDICATES-V1\0")
            .ok_or("schema")?;
        fn take<'a>(p: &mut &'a [u8], n: usize) -> Result<&'a [u8], &'static str> {
            if p.len() < n {
                return Err("truncated");
            }
            let (a, b) = p.split_at(n);
            *p = b;
            Ok(a)
        }
        fn u(p: &mut &[u8]) -> Result<u64, &'static str> {
            Ok(u64::from_le_bytes(take(p, 8)?.try_into().unwrap()))
        }
        fn i(p: &mut &[u8]) -> Result<i64, &'static str> {
            Ok(i64::from_le_bytes(take(p, 8)?.try_into().unwrap()))
        }
        let counts = [u(&mut p)?, u(&mut p)?, u(&mut p)?];
        if counts.contains(&0) {
            return Err("class count");
        }
        let prior = [i(&mut p)?, i(&mut p)?, i(&mut p)?];
        let mut bank = || -> Result<BTreeMap<String, [i64; 3]>, &'static str> {
            let n = usize::try_from(u(&mut p)?).map_err(|_| "length")?;
            if n > p.len() / 32 {
                return Err("impossible record count");
            }
            let mut out = BTreeMap::new();
            let mut last = None::<String>;
            for _ in 0..n {
                let len = usize::try_from(u(&mut p)?).map_err(|_| "length")?;
                let k = std::str::from_utf8(take(&mut p, len)?)
                    .map_err(|_| "utf8")?
                    .to_owned();
                if k.is_empty() || last.as_ref().is_some_and(|x| x >= &k) {
                    return Err("noncanonical feature");
                }
                last = Some(k.clone());
                let w = [i(&mut p)?, i(&mut p)?, i(&mut p)?];
                out.insert(k, w);
            }
            Ok(out)
        };
        let hypothesis = bank()?;
        let relations = bank()?;
        if !p.is_empty() {
            return Err("trailing bytes");
        }
        Ok(Self {
            counts,
            prior,
            hypothesis,
            relations,
        })
    }
}

// Exact source-backed formal grammar is intentionally narrow. Free-form
// natural-language proposals are never treated as proof by failing to parse.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Relation {
    Atom {
        subject: String,
        predicate: String,
        object: String,
        negated: bool,
    },
    Before(String, String),
    Quantity {
        owner: String,
        object: String,
        amount: i64,
        unit: String,
    },
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Fact {
    pub relation: Relation,
    pub start: usize,
    pub end: usize,
}
fn atom_ok(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
}
fn parse_line(s: &str) -> Option<Relation> {
    let w: Vec<_> = s.split_ascii_whitespace().collect();
    match w.as_slice() {
        ["FACT", "IS", a, b, c] if [a, b, c].iter().all(|s| atom_ok(s)) => Some(Relation::Atom {
            subject: a.to_string(),
            predicate: b.to_string(),
            object: c.to_string(),
            negated: false,
        }),
        ["FACT", "NOT", a, b, c] if [a, b, c].iter().all(|s| atom_ok(s)) => Some(Relation::Atom {
            subject: a.to_string(),
            predicate: b.to_string(),
            object: c.to_string(),
            negated: true,
        }),
        ["FACT", "BEFORE", a, b] if atom_ok(a) && atom_ok(b) && a != b => {
            Some(Relation::Before(a.to_string(), b.to_string()))
        }
        ["FACT", "EXACTLY", a, b, n, u] if atom_ok(a) && atom_ok(b) && atom_ok(u) => {
            Some(Relation::Quantity {
                owner: a.to_string(),
                object: b.to_string(),
                amount: n.parse().ok()?,
                unit: u.to_string(),
            })
        }
        _ => None,
    }
}
pub fn parse_facts(s: &Source) -> Option<Vec<Fact>> {
    let mut facts = Vec::new();
    let mut start = 0;
    for raw in s.raw().split_inclusive('\n') {
        let line = raw.trim_end_matches('\n');
        let r = parse_line(line)?;
        facts.push(Fact {
            relation: r,
            start,
            end: start + line.len(),
        });
        start += raw.len();
    }
    if facts.is_empty() {
        None
    } else {
        Some(facts)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Verdict {
    Entailed,
    Contradicted,
    Unknown,
    Inconsistent,
}
impl Verdict {
    pub fn class(self) -> Option<u8> {
        match self {
            Self::Entailed => Some(0),
            Self::Contradicted => Some(2),
            _ => None,
        }
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Certificate {
    Identity,
    ExactFact { index: usize },
    Opposite { index: usize },
    OrderPath { edges: Vec<usize>, inverse: bool },
}
fn opposite(x: &Relation, y: &Relation) -> bool {
    match (x, y) {
        (
            Relation::Atom {
                subject: a,
                predicate: p,
                object: o,
                negated: n,
            },
            Relation::Atom {
                subject: b,
                predicate: q,
                object: r,
                negated: m,
            },
        ) => a == b && p == q && o == r && n != m,
        (
            Relation::Quantity {
                owner: a,
                object: b,
                amount: c,
                unit: d,
            },
            Relation::Quantity {
                owner: e,
                object: f,
                amount: g,
                unit: h,
            },
        ) => a == e && b == f && d == h && c != g,
        _ => false,
    }
}
// Independent proof checker: re-read exact source spans, not feature-bank
// votes. A contradictory source cannot authorize arbitrary conclusions.
pub fn verify(src: &Ledger, cert: &Certificate) -> Verdict {
    if !src.intact() {
        return Verdict::Unknown;
    }
    if *cert == Certificate::Identity {
        return if src.premise.raw() == src.hypothesis.raw() {
            Verdict::Entailed
        } else {
            Verdict::Unknown
        };
    }
    let Some(p) = parse_facts(&src.premise) else {
        return Verdict::Unknown;
    };
    let Some(h) = parse_facts(&src.hypothesis) else {
        return Verdict::Unknown;
    };
    if h.len() != 1 {
        return Verdict::Unknown;
    }
    let goal = &h[0].relation;
    for f in &p {
        let Some(raw) = src.premise.raw().get(f.start..f.end) else {
            return Verdict::Unknown;
        };
        if parse_line(raw).as_ref() != Some(&f.relation) {
            return Verdict::Unknown;
        }
    }
    if p.iter().enumerate().any(|(i, f)| {
        p[i + 1..]
            .iter()
            .any(|g| opposite(&f.relation, &g.relation))
    }) {
        return Verdict::Inconsistent;
    }
    // Detect order cycles via an independent Kahn pass, never by absence of a
    // path; this catches inconsistent premise sets before a path is admitted.
    let mut incoming = BTreeMap::<&str, usize>::new();
    let mut outgoing = BTreeMap::<&str, Vec<&str>>::new();
    for f in &p {
        if let Relation::Before(a, b) = &f.relation {
            incoming.entry(a).or_insert(0);
            *incoming.entry(b).or_insert(0) += 1;
            outgoing.entry(a).or_default().push(b);
        }
    }
    let mut ready: VecDeque<_> = incoming
        .iter()
        .filter_map(|(&k, &n)| (n == 0).then_some(k))
        .collect();
    let mut done = 0;
    while let Some(node) = ready.pop_front() {
        done += 1;
        if let Some(children) = outgoing.get(node) {
            for child in children {
                let n = incoming.get_mut(child).unwrap();
                *n -= 1;
                if *n == 0 {
                    ready.push_back(child);
                }
            }
        }
    }
    if done != incoming.len() {
        return Verdict::Inconsistent;
    }
    match cert {
        Certificate::ExactFact { index } if p.get(*index).is_some_and(|f| &f.relation == goal) => {
            Verdict::Entailed
        }
        Certificate::Opposite { index }
            if p.get(*index).is_some_and(|f| opposite(&f.relation, goal)) =>
        {
            Verdict::Contradicted
        }
        Certificate::OrderPath { edges, inverse } => {
            let Relation::Before(a, b) = goal else {
                return Verdict::Unknown;
            };
            let (start, end) = if *inverse { (b, a) } else { (a, b) };
            let mut current = start.as_str();
            let mut seen = BTreeSet::from([current]);
            if edges.is_empty() {
                return Verdict::Unknown;
            }
            for &i in edges {
                let Some(Fact {
                    relation: Relation::Before(left, right),
                    ..
                }) = p.get(i)
                else {
                    return Verdict::Unknown;
                };
                if left != current || !seen.insert(right) {
                    return Verdict::Unknown;
                }
                current = right;
            }
            if current != end {
                return Verdict::Unknown;
            }
            if *inverse {
                Verdict::Contradicted
            } else {
                Verdict::Entailed
            }
        }
        _ => Verdict::Unknown,
    }
}
#[derive(Clone, Debug)]
struct Search {
    facts: Vec<Fact>,
    goal: Relation,
    queue: VecDeque<(String, Vec<usize>, bool)>,
    seen: BTreeSet<(String, bool)>,
}
impl Search {
    fn new(facts: Vec<Fact>, goal: Relation) -> Self {
        let mut queue = VecDeque::new();
        let mut seen = BTreeSet::new();
        if let Relation::Before(a, b) = &goal {
            queue.push_back((a.clone(), vec![], false));
            queue.push_back((b.clone(), vec![], true));
            seen.insert((a.clone(), false));
            seen.insert((b.clone(), true));
        }
        Self {
            facts,
            goal,
            queue,
            seen,
        }
    }
    /// One actual graph expansion; no fixed semantic depth.
    fn next(&mut self) -> Option<Option<Certificate>> {
        let (node, path, inverse) = self.queue.pop_front()?;
        let (a, b) = match &self.goal {
            Relation::Before(a, b) => (a, b),
            _ => unreachable!(),
        };
        if !path.is_empty() && ((!inverse && &node == b) || (inverse && &node == a)) {
            return Some(Some(Certificate::OrderPath {
                edges: path,
                inverse,
            }));
        }
        for (i, f) in self.facts.iter().enumerate() {
            if let Relation::Before(left, right) = &f.relation {
                if left == &node && self.seen.insert((right.clone(), inverse)) {
                    let mut q = path.clone();
                    q.push(i);
                    self.queue.push_back((right.clone(), q, inverse));
                }
            }
        }
        Some(None)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Obligation {
    Source,
    Views,
    Route,
    Proposal,
    Counterproof,
    Closure,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Snapshot {
    pub depth: u32,
    pub executed: u32,
    pub pending: usize,
    pub proposal: Option<u8>,
    pub relation_only: Option<u8>,
    pub hypothesis_only: Option<u8>,
    pub verdict: Verdict,
    pub terminal: bool,
    pub evidence_count: usize,
}
/// Transactional working state; exact source is immutable, scores never become
/// tokens. Every step retires an obligation, expands a proof frontier, or halts.
pub struct Recurrent<'a> {
    source: Ledger,
    baseline: Prediction,
    bank: &'a RuleBank,
    views: Option<Views>,
    pending: BTreeSet<Obligation>,
    relation: Option<Proposal>,
    hypothesis: Option<Proposal>,
    proposal: Option<Proposal>,
    search: Option<Search>,
    certificate: Option<Certificate>,
    verdict: Verdict,
    executed: u32,
    terminal: bool,
}
impl<'a> Recurrent<'a> {
    pub fn new(source: Ledger, baseline: Prediction, bank: &'a RuleBank) -> Self {
        Self {
            source,
            baseline,
            bank,
            views: None,
            pending: BTreeSet::from([
                Obligation::Source,
                Obligation::Views,
                Obligation::Route,
                Obligation::Proposal,
                Obligation::Counterproof,
                Obligation::Closure,
            ]),
            relation: None,
            hypothesis: None,
            proposal: None,
            search: None,
            certificate: None,
            verdict: Verdict::Unknown,
            executed: 0,
            terminal: false,
        }
    }
    pub fn tick(&mut self, depth: u32) -> Snapshot {
        if !self.terminal {
            if let Some(&next) = self.pending.iter().next() {
                self.executed += 1;
                match next {
                    Obligation::Source => {
                        assert!(self.source.intact());
                        // No rewriting of original facts. Exact identity can
                        // resolve the proof without a classifier.
                        if self.source.premise.raw() == self.source.hypothesis.raw() {
                            self.certificate = Some(Certificate::Identity);
                        }
                        self.pending.remove(&next);
                    }
                    Obligation::Views => {
                        self.views = Some(Views::from_ledger(&self.source, &self.baseline));
                        self.pending.remove(&next);
                    }
                    Obligation::Route => {
                        let v = self.views.as_ref().unwrap();
                        self.relation = Some(self.bank.relation_only(v));
                        self.hypothesis = Some(self.bank.hypothesis_only(v));
                        self.pending.remove(&next);
                    }
                    Obligation::Proposal => {
                        self.proposal = Some(self.bank.full(self.views.as_ref().unwrap()));
                        self.pending.remove(&next);
                    }
                    Obligation::Counterproof => {
                        // Independent formal proof proposal; unresolved
                        // language never turns into a false/neutral proof.
                        if self.certificate.is_none() {
                            if let (Some(p), Some(h)) = (
                                parse_facts(&self.source.premise),
                                parse_facts(&self.source.hypothesis),
                            ) {
                                if h.len() == 1 {
                                    let goal = &h[0].relation;
                                    if let Some(i) = p.iter().position(|f| &f.relation == goal) {
                                        self.certificate =
                                            Some(Certificate::ExactFact { index: i });
                                    } else if let Some(i) =
                                        p.iter().position(|f| opposite(&f.relation, goal))
                                    {
                                        self.certificate = Some(Certificate::Opposite { index: i });
                                    } else if matches!(goal, Relation::Before(..)) {
                                        self.search = Some(Search::new(p, goal.clone()));
                                    }
                                }
                            }
                        }
                        self.pending.remove(&next);
                    }
                    Obligation::Closure => {
                        if let Some(search) = self.search.as_mut() {
                            match search.next() {
                                Some(Some(c)) => {
                                    self.certificate = Some(c);
                                    self.search = None;
                                }
                                Some(None) => {}
                                None => {
                                    self.search = None;
                                }
                            }
                        }
                        if self.search.is_none() {
                            self.verdict = self
                                .certificate
                                .as_ref()
                                .map(|c| verify(&self.source, c))
                                .unwrap_or(Verdict::Unknown);
                            self.pending.remove(&next);
                            self.terminal = true;
                        }
                    }
                }
            }
        }
        let proposal = if self.verdict.class().is_some() {
            self.verdict.class()
        } else {
            self.proposal
                .map(|x| x.class)
                .unwrap_or(Some(self.baseline.class))
        };
        Snapshot {
            depth,
            executed: self.executed,
            pending: self.pending.len(),
            proposal,
            relation_only: self.relation.and_then(|x| x.class),
            hypothesis_only: self.hypothesis.and_then(|x| x.class),
            verdict: self.verdict,
            terminal: self.terminal,
            evidence_count: self.proposal.map(|x| x.predicates).unwrap_or(0),
        }
    }
}
impl Inference {
    pub fn semantic_r2<'a>(
        &self,
        p: &str,
        h: &str,
        bank: &'a RuleBank,
    ) -> Result<Recurrent<'a>, &'static str> {
        let baseline = self.predict(p, h, Some(Mode::Apply))?;
        Ok(Recurrent::new(Ledger::new(p, h), baseline, bank))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn base() -> Prediction {
        Prediction {
            class: 0,
            page: 0,
            terms: 1,
            scores: [1, 0, 0],
        }
    }
    fn bank() -> RuleBank {
        let mut t = SemanticTutor::default();
        for y in 0..3 {
            t.teach(
                &Ledger::new("source example", "hypothesis example"),
                &base(),
                y,
            )
            .unwrap();
        }
        t.freeze().unwrap()
    }
    #[test]
    fn exact_source_identity_and_roles() {
        let s = Ledger::new("Ada owns five coins.", "Bea owns five coins.");
        assert!(s.intact());
        assert_ne!(s.premise, s.hypothesis);
        assert_eq!(verify(&s, &Certificate::Identity), Verdict::Unknown);
    }
    #[test]
    fn proof_is_scoped_and_checked() {
        let s = Ledger::new("FACT IS Ada owns coins", "FACT NOT Ada owns coins");
        assert_eq!(
            verify(&s, &Certificate::Opposite { index: 0 }),
            Verdict::Contradicted
        );
        assert_eq!(
            verify(&s, &Certificate::ExactFact { index: 0 }),
            Verdict::Unknown
        );
        assert_eq!(
            verify(
                &Ledger::new("Ada owns coins", "Ada does not own coins"),
                &Certificate::Opposite { index: 0 }
            ),
            Verdict::Unknown
        );
    }
    #[test]
    fn goal_closure_and_cycles() {
        let b = bank();
        let l = Ledger::new(
            "FACT BEFORE a b\nFACT BEFORE b c\nFACT BEFORE c d",
            "FACT BEFORE a d",
        );
        let mut s = Recurrent::new(l, base(), &b);
        let mut t = s.tick(1);
        for d in 2..=256 {
            t = s.tick(d);
        }
        assert!(t.terminal);
        assert_eq!(t.verdict, Verdict::Entailed);
        assert!(t.executed < 256);
        let cyc = Ledger::new("FACT BEFORE a b\nFACT BEFORE b a", "FACT BEFORE a b");
        assert_eq!(
            verify(&cyc, &Certificate::ExactFact { index: 0 }),
            Verdict::Inconsistent
        );
    }
    #[test]
    fn checkpoint_and_tied_proposals() {
        let b = bank();
        let x = b.checkpoint();
        assert_eq!(RuleBank::restore(&x).unwrap().checkpoint(), x);
        assert!(RuleBank::restore(&x[..x.len() - 1]).is_err());
        assert!(unique([0, 0, 0], 3).class.is_none());
    }
    #[test]
    fn fixed_log() {
        assert_eq!(log2_q20(1), 0);
        assert_eq!(log2_q20(2), 1 << 20);
        assert_eq!(log2_q20(1024), 10 << 20);
    }
}
