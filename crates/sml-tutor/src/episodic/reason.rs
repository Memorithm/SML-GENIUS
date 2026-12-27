//! Operators over statements of several sessions. Each result cites every
//! statement it used and fits the shared evidence budget, or is refused.
use super::{
    calendar::{self, Grain},
    lexicon,
    memory::{Hit, Memory, Term, Voice},
    moment,
    plan::{Operation, Plan, Version},
    quantity::{self, Quantity, Unit},
    reader::{Place, Question, Reader, Sentence},
    roles::{Parsed, Role},
    signature::key,
    syntax::{Node, Syntax},
    text,
};
use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
};

pub const BUDGET: usize = 1024;
/// The speaker replaces an earlier statement.
const CORRECT: &[&str] = &[
    "correction",
    "i was wrong",
    "i was off",
    "i was mistaken",
    "the correct date",
    "the right date",
    "i misspoke",
    "je rectifie",
    "rectification",
    "je corrige",
    "je me suis trompé",
    "la bonne date",
    "la date exacte",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub text: String,
    pub evidence: Vec<usize>,
    pub operator: &'static str,
}
#[derive(Clone, Copy, Debug)]
struct Anchor {
    statement: usize,
    day: i32,
    score: f32,
    grain: Grain,
}
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Weighted support required for a dated event.
    pub event: f32,
    /// Weighted support required for a typed value.
    pub value: f32,
    /// Support required when a period already restricts the candidates.
    pub period: f32,
    /// Support required before free extraction.
    pub span: f32,
    /// Support from which other statements compete with the best one.
    pub rival: f32,
    /// Share of the best score that a later observation needs to revise it.
    pub revision: f32,
    /// Weight of the memory score against the reader votes, in log units.
    pub weight: f32,
    /// A memory of everything always holds a passage that looks right. Share
    /// of its votes that a free extraction then needs, unless its statement
    /// supports the whole question. An undated event must also tell the
    /// requested action of the requested actor. Zero asks for neither.
    pub certainty: f32,
}
impl Limits {
    pub fn lasting() -> Self {
        Self {
            rival: 0.2,
            weight: 10.,
            certainty: 0.35,
            ..Self::default()
        }
    }
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            event: 0.45,
            value: 0.45,
            period: 0.2,
            span: 0.4,
            rival: 0.4,
            revision: 0.55,
            weight: 20.,
            certainty: 0.,
        }
    }
}

/// One typed observation with its score for the current request.
#[derive(Clone, Debug)]
struct Seen {
    value: Quantity,
    statement: usize,
    support: f32,
    score: f32,
}

pub struct Reasoner<'a> {
    pub memory: &'a Memory<'a>,
    pub now: Option<i32>,
    pub limits: Limits,
    pub reader: Option<&'a Reader>,
    /// Finds the action that a question is about.
    pub syntax: Option<&'a Syntax>,
    /// The memory speaks of the subject and rules an answer out: withdrawn or
    /// contested observation, other actor, opposite action, reversed order.
    /// Abstention is then the answer, not a gap for another reader.
    pub refused: Cell<bool>,
}

impl Reasoner<'_> {
    pub fn run(&self, plan: &Plan) -> Option<Answer> {
        self.run_observed(plan, None)
    }
    pub fn run_traced(
        &self,
        plan: &Plan,
        trace: &mut super::trace::ReasoningTrace,
    ) -> Option<Answer> {
        self.run_observed(plan, Some(trace))
    }
    fn run_observed(
        &self,
        plan: &Plan,
        mut trace: Option<&mut super::trace::ReasoningTrace>,
    ) -> Option<Answer> {
        let found = self.search_observed(plan, &mut trace);
        if found.is_none() {
            // Preserve the original short-circuit: do not call refuted on strict plans.
            let strict = plan.operation.strict();
            if strict || self.refuted(plan) {
                if let Some(t) = trace {
                    t.record(
                        "reasoner",
                        if strict {
                            "strict_plan_refusal"
                        } else {
                            "memory_refuted"
                        },
                        Some(plan.operation.trace_kind()),
                        &[],
                        None,
                        None,
                    );
                }
                return self.refuse();
            }
        }
        found
    }
    fn search_observed(
        &self,
        plan: &Plan,
        trace: &mut Option<&mut super::trace::ReasoningTrace>,
    ) -> Option<Answer> {
        for operation in std::iter::once(&plan.operation).chain(&plan.fallback) {
            if self.refused.get() {
                break;
            }
            let name = operation.trace_kind();
            if let Some(t) = trace.as_deref_mut() {
                t.record("operation", "attempt", Some(name), &[], None, None);
            }
            let Some(proposed) = self.dispatch(plan, operation) else {
                if let Some(t) = trace.as_deref_mut() {
                    t.record(
                        "operation",
                        if self.refused.get() {
                            "refused"
                        } else {
                            "no_candidate"
                        },
                        Some(name),
                        &[],
                        None,
                        None,
                    );
                }
                continue;
            };
            if let Some(t) = trace.as_deref_mut() {
                t.record(
                    "operation",
                    "candidate",
                    Some(proposed.operator),
                    &proposed.evidence,
                    None,
                    Some(&proposed.text),
                );
            }
            let Some(a) = self.settle(plan, proposed) else {
                if let Some(t) = trace.as_deref_mut() {
                    t.record(
                        "settle",
                        if self.refused.get() {
                            "refused"
                        } else {
                            "no_supported_candidate"
                        },
                        Some(name),
                        &[],
                        None,
                        None,
                    );
                }
                continue;
            };
            let mut ids = a.evidence.clone();
            ids.sort_unstable();
            ids.dedup();
            let bytes: usize = ids
                .iter()
                .map(|&i| self.memory.statements[i].text.len())
                .sum();
            if bytes <= BUDGET {
                if let Some(t) = trace.as_deref_mut() {
                    t.record(
                        "settle",
                        "within_budget",
                        Some(a.operator),
                        &ids,
                        Some(bytes),
                        Some(&a.text),
                    );
                }
                return Some(Answer { evidence: ids, ..a });
            }
            if let Some(t) = trace.as_deref_mut() {
                t.record(
                    "settle",
                    "evidence_budget_refusal",
                    Some(a.operator),
                    &ids,
                    Some(bytes),
                    None,
                );
            }
        }
        None
    }
    /// An explicit correction of the subject comes after the evidence. A date
    /// is replaced by the corrected one; any other answer is withheld.
    fn settle(&self, plan: &Plan, a: Answer) -> Option<Answer> {
        if let [id] = a.evidence[..] {
            let typed = matches!(a.operator, "date" | "value");
            if self.other(&plan.request, id) || typed && self.stranger(&plan.request, id) {
                return self.refuse();
            }
        }
        let last = a.evidence.iter().copied().max()?;
        let Some((id, withdrawn)) =
            self.revised(&plan.request, last, &a.evidence, a.operator == "date")
        else {
            // A correction that answers alone also cites what it replaces.
            let corrects = a.operator == "date"
                && self
                    .memory
                    .turn(last)
                    .any(|i| self.corrects(i) || self.recalls(i));
            let old = corrects
                .then(|| self.anchors(&plan.request))
                .into_iter()
                .flatten();
            let old = old
                .map(|o| o.statement)
                .find(|o| !self.memory.turn(last).contains(o));
            let mut a = a;
            a.evidence.extend(old);
            return Some(a);
        };
        if withdrawn {
            return self.refuse();
        }
        if a.operator != "date" {
            return None;
        }
        let (i, m) = self.memory.turn(id).find_map(|i| {
            let s = &self.memory.statements[i];
            // "on the 5th and not on the 3rd", "instead of the 3rd".
            let denied = |m: &calendar::Mention| {
                s.tokens[m.lo.saturating_sub(3)..m.lo].iter().any(|t| {
                    matches!(
                        t.lower.as_str(),
                        "not" | "non" | "instead" | "lieu" | "rather" | "pas"
                    )
                })
            };
            Some((
                i,
                s.mentions()
                    .into_iter()
                    .find(|m| m.grain == Grain::Day && !m.present && !denied(m))?,
            ))
        })?;
        let mut evidence = a.evidence;
        evidence.extend([id, i]);
        Some(Answer {
            text: self.date(i, m.day, plan.french),
            evidence,
            operator: "date",
        })
    }
    /// Shared words of a correction with every earlier turn that it may
    /// replace, by turn.
    fn targets(&self, correction: usize) -> BTreeMap<u32, f32> {
        let m = self.memory;
        let turn = m.turn(correction);
        let concepts: BTreeSet<u32> = turn.clone().flat_map(|i| m.subject(i)).collect();
        let mut shared = BTreeMap::new();
        for c in concepts {
            let used: BTreeSet<u32> = m
                .with(c)
                .filter(|&j| {
                    m.statements[j].user && !turn.contains(&j) && self.after(correction, j)
                })
                .filter(|&j| !m.turn(j).any(|k| self.corrects(k) || self.recalls(k)))
                .map(|j| m.statements[j].turn)
                .collect();
            let weight = ((m.statements.len() + 1) as f32 / (used.len() as f32 + 0.5)).ln();
            for t in used {
                *shared.entry(t).or_default() += weight;
            }
        }
        shared
    }
    /// A correction is aimed at the turn that shares most of its words. It
    /// says nothing of a cited turn that shares fewer.
    fn aimed(&self, correction: usize, cited: usize) -> bool {
        let best = |v: &BTreeMap<u32, f32>| {
            let top = v.values().copied().fold(0., f32::max);
            v.iter()
                .filter(|t| *t.1 >= top - 1e-3)
                .map(|t| *t.0)
                .collect::<BTreeSet<u32>>()
        };
        let mut own = BTreeSet::from([self.memory.statements[cited].turn]);
        if self
            .memory
            .turn(cited)
            .any(|k| self.corrects(k) || self.recalls(k))
        {
            own = best(&self.targets(cited));
        }
        let target = best(&self.targets(correction));
        target.is_empty() || !target.is_disjoint(&own)
    }
    fn corrects(&self, id: usize) -> bool {
        let low = self.memory.statements[id]
            .text
            .to_lowercase()
            .replace('’', "'");
        CORRECT.iter().any(|w| low.contains(w))
    }
    fn refuse<T>(&self) -> Option<T> {
        self.refused.set(true);
        None
    }
    /// The request asks what the speaker does, and the statement tells that
    /// somebody else does it: "my son visits the library".
    fn other(&self, request: &str, id: usize) -> bool {
        let q = text::tokenize(request);
        let own = |t: &str| matches!(t, "i" | "je" | "j" | "we" | "nous" | "on");
        let Some(i) = q.iter().position(|t| own(&t.lower)) else {
            return false;
        };
        // "règle-t-on" puts the verb first, "ai-je réglé" its auxiliary.
        let turned = i > 0 && request[q[i - 1].hi..q[i].lo].contains('-');
        let first = q[..i].iter().rfind(|t| t.lower != "t").filter(|_| turned);
        let first = first.filter(|t| !text::stop(&t.lower));
        let mut next = q[i + 1..].iter().filter(|t| !text::stop(&t.lower));
        let Some(verb) = first.or_else(|| next.next()) else {
            return false;
        };
        let verb = lexicon::concept(&verb.lemma);
        let t = &self.memory.statements[id].tokens;
        let word = |i: usize| t[i].lower.as_str();
        let mut said = (1..t.len())
            .filter(|&i| lexicon::concept(&t[i].lemma) == verb)
            .peekable();
        said.peek().is_some()
            && said.all(|i| {
                let owner = |k: usize| {
                    matches!(
                        word(k),
                        "my" | "mon" | "ma" | "his" | "her" | "our" | "notre"
                    )
                };
                (i >= 2 && owner(i - 2)
                    || matches!(
                        word(i - 1),
                        "he" | "she" | "they" | "il" | "elle" | "ils" | "elles"
                    ))
                    && !t[..i].iter().any(|t| own(&t.lower))
            })
    }
    /// "I lost track of the number of tokens", "mon décompte est à vérifier":
    /// the speaker no longer vouches for a count.
    fn unsure(t: &[text::Token]) -> bool {
        const COUNT: &[&str] = &[
            "number",
            "count",
            "inventory",
            "tally",
            "total",
            "many",
            "much",
            "nombre",
            "décompte",
            "inventaire",
            "compte",
            "combien",
            "figure",
            "chiffre",
        ];
        const DOUBTED: &[&str] = &[
            "unconfirmed",
            "unverified",
            "uncertain",
            "unsure",
            "unreliable",
            "incertain",
            "incertaine",
        ];
        const KNOWN: &[&str] = &[
            "know",
            "guarantee",
            "confirm",
            "confirmed",
            "verify",
            "verified",
            "check",
            "checked",
            "sure",
            "certain",
            "remember",
            "recall",
            "track",
            "sais",
            "garantir",
            "confirmer",
            "vérifier",
            "sûr",
            "sûre",
            "certaine",
            "souviens",
            "rappelle",
        ];
        const NOT: &[&str] = &[
            "not", "no", "longer", "n't", "t", "never", "cannot", "lost", "be", "à", "plus", "pas",
            "ne",
        ];
        let on = |i: usize, l: &[&str]| l.contains(&t[i].lower.as_str());
        (0..t.len()).any(|i| on(i, COUNT))
            && (0..t.len()).any(|i| {
                on(i, DOUBTED) || on(i, KNOWN) && (i.saturating_sub(3)..i).any(|k| on(k, NOT))
            })
    }
    /// Recorded after the reference, by day and then by position.
    /// "Actually, the cleaning was on May 3": common words of conversation,
    /// which correct a date only when they give another one.
    fn recalls(&self, id: usize) -> bool {
        const SOFT: &[&str] = &[
            "actually",
            "in fact",
            "misread",
            "my mistake",
            "i meant",
            "en fait",
            "en réalité",
            "mal lu",
            "au temps pour moi",
            "autant pour moi",
            "je voulais dire",
            "sorry",
            "oops",
            "wrong da",
            "what i said",
            "what i told",
            "scratch that",
            "forget what",
            "ce que j'ai dit",
            "oublie",
            "by mistake",
            "désolé",
            "pardon",
            "oups",
            "mauvaise date",
            "mauvais jour",
            "par erreur",
            "erreur de ma part",
        ];
        let dates = self.memory.statements[id].mentions();
        dates.iter().any(|m| m.grain == Grain::Day && !m.present)
            && self.memory.turn(id).any(|i| {
                let low = self.memory.statements[i].text.to_lowercase();
                let low = low.replace('’', "'");
                SOFT.iter().any(|w| low.contains(w))
            })
    }
    fn after(&self, i: usize, id: usize) -> bool {
        let s = &self.memory.statements;
        match (s[i].day, s[id].day) {
            (Some(a), Some(b)) if a != b => a > b,
            _ => i >= self.memory.turn(id).end,
        }
    }
    /// Later turn that corrects or withdraws what the request is about.
    fn revised(
        &self,
        request: &str,
        after: usize,
        cited: &[usize],
        date: bool,
    ) -> Option<(usize, bool)> {
        const WITHDRAW: &[&str] = &[
            "i retract",
            "i withdraw",
            "i take back",
            "disregard",
            "je retire",
            "je me rétracte",
            "ne tiens pas compte",
        ];
        let terms = self.terms(request, Voice::User);
        let top = terms.iter().map(|t| t.weight).fold(0., f32::max);
        let mut best: Option<(f32, usize, bool)> = None;
        for i in (0..self.memory.statements.len())
            .filter(|i| !cited.contains(i) && self.after(*i, after))
        {
            let s = &self.memory.statements[i];
            if !s.user || s.question || s.text.len() > 400 {
                continue;
            }
            let low = s.text.to_lowercase().replace('’', "'");
            let has = |l: &[&str]| l.iter().any(|w| low.contains(w));
            let unsure = Self::unsure(&s.tokens);
            let withdrawn = has(WITHDRAW) || unsure;
            let soft = !withdrawn && !self.corrects(i);
            if soft && !(date && self.recalls(i)) {
                continue;
            }
            if (unsure || soft)
                && !terms
                    .iter()
                    .all(|t| t.weight < 0.5 * top || self.memory.supports(i, t))
            {
                continue;
            }
            // The turn must name the subject, and the best match wins.
            let said = |t: &&Term| self.memory.turn(i).any(|k| self.memory.supports(k, t));
            let about: Vec<f32> = terms.iter().filter(said).map(|t| t.weight).collect();
            let score = about.iter().sum::<f32>();
            if about.iter().any(|w| *w >= 0.5 * top)
                && best.is_none_or(|b| score >= b.0)
                && self.aimed(i, after)
            {
                best = Some((score, i, withdrawn));
            }
        }
        best.map(|b| (b.1, b.2))
    }
    /// A fully written date keeps its year. Otherwise the day and the month
    /// are what the statement said.
    fn date(&self, id: usize, day: i32, french: bool) -> String {
        let s = &self.memory.statements[id];
        let year = |m: &calendar::Mention| {
            s.tokens[m.lo..m.hi.min(s.tokens.len())]
                .iter()
                .any(|t| t.lower.contains("20") && t.lower.len() >= 4)
        };
        if french
            || s.mentions()
                .iter()
                .any(|m| m.day == day && m.grain == Grain::Day && year(m))
        {
            return calendar::iso(day);
        }
        let (_, m, d) = calendar::civil(day);
        format!("{} {}{}", moment::MONTHS[m as usize - 1], d, suffix(d))
    }
    /// The statement tells the opposite action: sent is not received.
    fn opposite(&self, terms: &[Term], id: usize) -> bool {
        const PAIRS: &[(&str, &str)] = &[
            ("send", "receive"),
            ("buy", "sell"),
            ("open", "close"),
            ("begin", "finish"),
            ("borrow", "lend"),
            ("borrow", "return"),
            ("emprunter", "rendre"),
            ("install", "remove"),
            ("submit", "withdraw"),
            ("arrive", "depart"),
            ("hire", "fire"),
            ("start", "stop"),
        ];
        let word = |w: &str| lexicon::concept(&text::lemma(w)).to_owned();
        let off = ["cancel", "cancelled", "canceled", "annuler", "annulé"].map(word);
        if off.iter().any(|w| self.memory.says(id, w))
            && !terms.iter().any(|t| off.contains(&t.lemma))
        {
            return true;
        }
        PAIRS
            .iter()
            .flat_map(|&(a, b)| [(a, b), (b, a)])
            .any(|(a, b)| {
                let (a, b) = (word(a), word(b));
                terms.iter().any(|t| t.lemma == a)
                    && !self.memory.says(id, &a)
                    && self.memory.says(id, &b)
            })
    }
    /// The memory speaks of the subject, but tells the opposite action or
    /// withdraws the fact. Abstention is then the answer, not a gap.
    fn refuted(&self, plan: &Plan) -> bool {
        let Operation::When { about } = &plan.operation else {
            return false;
        };
        let (terms, hits) = self.hits(about, Voice::User);
        let near: Vec<&Hit> = hits
            .iter()
            .filter(|h| h.score >= self.limits.event && self.named(&terms, h.statement))
            .take(8)
            .collect();
        if let Some(h) = near.first() {
            return self.opposite(&terms, h.statement)
                || self.supposed(about, &terms, h.statement)
                || self
                    .revised(&plan.request, h.statement, &[], true)
                    .is_some_and(|r| r.1);
        }
        // The requested action was never told at all, its opposite was told
        // of the very same object.
        hits.first().is_some_and(|h| {
            let known = |t: &&Term| self.memory.supports(h.statement, t);
            let absent: Vec<&Term> = terms.iter().filter(|t| !known(t)).collect();
            absent.len() == 1
                && terms.len() > 1
                && self.named(&terms, h.statement)
                && self.opposite(&terms, h.statement)
        })
    }
    fn dispatch(&self, plan: &Plan, operation: &Operation) -> Option<Answer> {
        let fr = plan.french;
        match operation {
            Operation::Interval {
                unit,
                first,
                second,
                later,
            } => self.interval(plan, *unit, first, second.as_deref(), *later),
            Operation::Since { state, at, .. } => self.since(plan, state, at.as_deref()),
            Operation::Choice {
                options,
                context,
                last,
            } => self.choice(plan, options, context, *last),
            Operation::Order { events } => self.order(events, fr),
            Operation::Combine {
                unit,
                parts,
                subtract,
            } => self.combine(plan, *unit, parts, *subtract),
            Operation::Total { unit, about } => self.total(plan, *unit, about, false),
            Operation::Each { unit, about } => self.total(plan, *unit, about, true),
            Operation::Value { unit, noun, about } => {
                let (q, id, added) = self.value(plan, *unit, noun, about)?;
                let s = &self.memory.statements[id];
                let text = match q.unit {
                    // An hour is given as it was written.
                    Unit::Clock => s.text[s.tokens[q.lo].lo..s.tokens[q.hi - 1].hi].to_owned(),
                    _ => quantity::render(q.hundredths, q.unit, fr),
                };
                let mut evidence = vec![id];
                evidence.extend(added);
                Some(Answer {
                    text,
                    evidence,
                    operator: "value",
                })
            }
            Operation::Gap { unit, noun, about } => self.gap(plan, *unit, noun, about),
            Operation::Change { noun, about, down } => self.change(plan, noun, about, *down),
            Operation::Risk { about } => self.risk(about),
            Operation::Share { about } => self.share(plan, about),
            Operation::Age { at, older } => self.age(at.as_deref(), *older),
            Operation::Count { noun, about } => self.count(plan, noun, about),
            Operation::Weekday { about } => self.weekday(plan, about),
            Operation::Item { index, about } => self.item(plan, *index, about),
            Operation::When { about } => self.when(plan, about),
            Operation::Joint { unit, about } => self.joint(plan, *unit, about),
            Operation::Relation { first, second } => self.relation(plan, first, second),
            Operation::Mention { phrase, last } => self.mention(phrase, *last),
            Operation::Span { about } => self.span(plan, about),
        }
    }

    /// A rare term absent from the turn means that the memory describes
    /// something else. Refuse instead of answering about a neighbour.
    fn grounded(&self, terms: &[Term], h: &Hit) -> bool {
        let same = self.memory.session(h.statement);
        terms
            .iter()
            .filter(|t| t.name)
            .all(|t| same.iter().any(|&i| self.memory.supports(i, t)))
    }
    /// All names of a question must be in the session, and at least half of
    /// them in the turn that gives a date or a number.
    fn named(&self, terms: &[Term], id: usize) -> bool {
        let same = self.memory.session(id);
        let names: Vec<&Term> = terms.iter().filter(|t| t.name).collect();
        if !names
            .iter()
            .all(|t| same.iter().any(|&i| self.memory.supports(i, t)))
        {
            return false;
        }
        let known = names
            .iter()
            .filter(|t| self.memory.turn(id).any(|i| self.memory.supports(i, t)))
            .count();
        2 * known >= names.len()
    }
    /// Actions that answer each other: "from whom did I buy" and "Ana sold
    /// me", "where do I keep" and "I moved it to".
    fn widen(&self, request: &str, terms: &mut [Term]) {
        const CONVERSE: &[&[&str]] = &[
            &["buy", "sell"],
            &["borrow", "lend"],
            &["receive", "give", "send"],
            &["learn", "teach"],
        ];
        const PLACE: &[&[&str]] = &[&[
            "keep",
            "store",
            "put",
            "move",
            "place",
            "leave",
            "park",
            "garder",
            "ranger",
            "déplacer",
            "mettre",
            "poser",
            "stocker",
            "laisser",
        ]];
        let q = text::tokenize(request);
        let asks = |l: &[&str]| q.iter().any(|t| l.contains(&t.lower.as_str()));
        let first = q.first().map_or("", |t| t.lower.as_str());
        let person = asks(&["whom"]) || matches!(first, "who" | "qui") || {
            let next = q.get(1).map_or("", |t| t.lower.as_str());
            matches!((first, next), ("à" | "de", "qui"))
        };
        let groups = match () {
            () if person => CONVERSE,
            () if matches!(first, "where" | "où") => PLACE,
            () => return,
        };
        for g in groups {
            let words = || {
                g.iter()
                    .map(|w| lexicon::concept(&text::lemma(w)).to_owned())
            };
            for t in terms.iter_mut() {
                if words().any(|w| self.memory.means(&w, t)) {
                    words().for_each(|w| self.memory.widen(t, &w));
                }
            }
        }
    }
    /// Request terms weighted by their rarity in this memory, smoothed by
    /// their rarity in ordinary language: a short memory knows no rarity.
    fn terms(&self, request: &str, voice: Voice) -> Vec<Term> {
        let mut terms = self.memory.terms(request, voice);
        self.widen(request, &mut terms);
        let Some(r) = self.reader else { return terms };
        const WEIGHT: f32 = 300.;
        const LENGTH: f32 = 15.;
        for t in &mut terms {
            let m = r.senses.get(&t.surface);
            let common = if m.coarse == 0 {
                0.
            } else {
                (LENGTH * (-f32::from(m.rarity)).exp()).min(1.)
            };
            t.weight = ((t.total + 1. + WEIGHT) / (t.seen + 0.5 + WEIGHT * common))
                .ln()
                .max(0.1);
        }
        terms
    }
    fn hits(&self, request: &str, voice: Voice) -> (Vec<Term>, Vec<Hit>) {
        let terms = self.terms(request, voice);
        let hits = self.found(&terms, voice);
        (terms, hits)
    }
    fn found(&self, terms: &[Term], voice: Voice) -> Vec<Hit> {
        let mut hits = self.memory.search(terms, voice);
        if self.limits.certainty > 0. {
            self.memory.replies(terms, voice, &mut hits);
        }
        if voice == Voice::User {
            self.neighbours(terms, &mut hits);
        }
        hits
    }
    /// "What did I adopt in April 2022?": the statement carries its day apart
    /// from its words, so that the date is no word to look for.
    fn undated(&self, about: &str, terms: &mut Vec<Term>) -> bool {
        let t = text::tokenize(about);
        let said = calendar::mentions(&t, about, self.now.unwrap_or(0));
        let period = said
            .iter()
            .find(|m| m.grain != Grain::Year && !m.present)
            .map_or(&[][..], |m| &t[m.lo..m.hi]);
        let before = terms.len();
        terms.retain(|v| !period.iter().any(|w| w.lower == v.surface));
        terms.len() < before
    }
    /// "I greased the winch" beside "I greased the crane": two statements of
    /// one form about two objects. When the request names the object of the
    /// first one, the second one is no evidence.
    fn neighbours(&self, terms: &[Term], hits: &mut Vec<Hit>) {
        let m = self.memory;
        let words = |i: usize| &m.statements[i].tokens;
        let free = |t: &text::Token| {
            !text::stop(&t.lower)
                && !quantity::word(&t.lower)
                && !t.lower.starts_with(|c: char| c.is_ascii_digit())
                && calendar::month(&t.lower).is_none()
        };
        let twin = |a: usize, b: usize| {
            let (x, y) = (words(a), words(b));
            let has = |v: &[text::Token], l: &str| v.iter().any(|t| t.lemma == l);
            // Half of the content is shared, and as many function words stand
            // around it: "du scanner" and "de la serre".
            let content = |v: &[text::Token]| v.iter().filter(|t| free(t)).count();
            let shape = |v: &[text::Token]| v.iter().filter(|t| text::stop(&t.lower)).count();
            let same = x.iter().filter(|t| free(t) && has(y, &t.lemma)).count();
            let (c, s) = (content(x).max(content(y)), shape(x).abs_diff(shape(y)));
            if same == 0 || same * 2 < c || s > 3 {
                return false;
            }
            // Another object stands where the requested one was.
            (0..x.len()).any(|i| {
                let asked = |t: &&Term| m.means(lexicon::concept(&x[i].lemma), t);
                let gone = terms.iter().find(asked);
                let near = i.saturating_sub(2)..(i + 3).min(y.len());
                gone.is_some_and(|t| !m.turn(b).any(|k| m.supports(k, t)))
                    && near.into_iter().any(|j| {
                        let l = lexicon::concept(&y[j].lemma);
                        free(&y[j]) && !has(x, &y[j].lemma) && !terms.iter().any(|t| m.means(l, t))
                    })
            })
        };
        let best: Vec<usize> = hits.iter().take(12).map(|h| h.statement).collect();
        let covers =
            |a: usize, b: usize| terms.iter().all(|t| m.supports(a, t) || !m.supports(b, t));
        let mut rank = 0;
        hits.retain(|h| {
            rank += 1;
            let b = h.statement;
            rank > 60 || !best.iter().any(|&a| a != b && covers(a, b) && twin(a, b))
        });
    }
    /// The statement only supposes what is asked: "if the crane stops, …".
    fn supposed(&self, request: &str, terms: &[Term], id: usize) -> bool {
        let mark = |w: &str| matches!(w, "if" | "unless" | "si" | "s");
        if text::tokenize(request).iter().any(|t| mark(&t.lower)) {
            return false;
        }
        let s = &self.memory.statements[id];
        let t = &s.tokens;
        let Some(i) = (0..t.len()).find(|&i| {
            let opens = i == 0 || s.text[t[i - 1].hi..t[i].lo].contains([',', ';', ':']);
            let il = |k: usize| t.get(k).is_some_and(|v| v.lower.starts_with("il"));
            let real = opens || t[i].lower != "si" || promise(&t[..i]);
            mark(&t[i].lower) && real && (t[i].lower != "s" || il(i + 1))
        }) else {
            return false;
        };
        // "I will sell the crane if …" has sold nothing yet.
        let start = (1..=i)
            .rfind(|&k| s.text[t[k - 1].hi..t[k].lo].contains([',', ';', ':']))
            .unwrap_or(0);
        let i = if promise(&t[start..i]) { start } else { i };
        let end = (i + 1..t.len())
            .find(|&k| s.text[t[k - 1].hi..t[k].lo].contains([',', ';', ':']))
            .unwrap_or(t.len());
        let places = self.places(id, terms);
        !places.is_empty() && places.iter().all(|p| (i..end).contains(p))
    }
    /// Day asserted by a statement for the requested event, and whether the
    /// statement says it. The expression closest to a requested word wins, the
    /// recording day is the fallback.
    fn day(&self, id: usize, terms: &[Term], request: &str) -> Option<(i32, Grain, bool)> {
        let s = &self.memory.statements[id];
        let recorded = s.day?;
        let places = self.places(id, terms);
        // The beginning of a state is known by its duration.
        if terms
            .iter()
            .any(|t| matches!(t.lemma.as_str(), "begin" | "commenc"))
        {
            if let Some(q) = self.lasting(id).into_iter().next() {
                return Some((recorded - length(&q)?, Grain::Week, true));
            }
        }
        let near = |m: &calendar::Mention| {
            places
                .iter()
                .map(|&p| {
                    if p < m.lo {
                        m.lo - p
                    } else {
                        p.saturating_sub(m.hi)
                    }
                })
                .min()
                .unwrap_or(99)
        };
        // `the March 15th issue`: a date in the request names the object.
        let asked = request.to_lowercase();
        let object = |m: &calendar::Mention| {
            let (a, b) = (s.tokens[m.lo].lo, s.tokens[m.hi.min(s.tokens.len()) - 1].hi);
            m.grain == Grain::Day && m.hi > m.lo + 1 && asked.contains(&s.text[a..b].to_lowercase())
        };
        let mut all = s.mentions();
        all.retain(|m| m.day <= recorded + 45);
        if all.iter().any(|m| !object(m)) {
            all.retain(|m| !object(m));
        }
        let best = all
            .into_iter()
            .min_by_key(|m| (near(m), m.grain))
            .filter(|m| near(m) <= 25);
        if let Some(m) = best {
            return Some((m.day, m.grain, true));
        }
        // `My mixer broke again. I had to repair mine last month.`
        let turn = self.memory.turn(id);
        let next = [id + 1, id.wrapping_sub(1)]
            .into_iter()
            .filter(|i| turn.contains(i))
            .find_map(|i| {
                let n = &self.memory.statements[i];
                let refers = n.tokens.iter().any(|t| {
                    matches!(
                        t.lower.as_str(),
                        "it" | "mine" | "them" | "they" | "one" | "l" | "elle"
                    )
                });
                let event = !n.question
                    && !n.intention
                    && (refers || terms.iter().any(|t| self.memory.supports(i, t)));
                event
                    .then(|| n.mentions())
                    .into_iter()
                    .flatten()
                    .find(|m| !m.present && m.day <= recorded)
            });
        if let Some(m) = next {
            return Some((m.day, m.grain, true));
        }
        // The recording day of an announced event is not its day.
        let ahead = s
            .tokens
            .iter()
            .any(|t| matches!(t.lower.as_str(), "upcoming" | "prochain" | "prochaine"));
        (!ahead).then_some((recorded, Grain::Day, false))
    }
    /// Following sentence of the same turn when it refers back by a pronoun.
    fn sequel(&self, id: usize) -> Option<usize> {
        let next = id + 1;
        let s = self
            .memory
            .turn(id)
            .contains(&next)
            .then(|| &self.memory.statements[next])?;
        let refers = s.tokens.iter().any(|t| {
            matches!(
                t.lower.as_str(),
                "it" | "he"
                    | "she"
                    | "they"
                    | "them"
                    | "mine"
                    | "him"
                    | "her"
                    | "il"
                    | "elle"
                    | "l"
            )
        });
        (refers && !s.question).then_some(next)
    }
    fn places(&self, id: usize, terms: &[Term]) -> Vec<usize> {
        let t = &self.memory.statements[id].tokens;
        (0..t.len())
            .filter(|&i| {
                let c = lexicon::concept(&t[i].lemma);
                terms.iter().any(|r| self.memory.means(c, r))
            })
            .collect()
    }
    /// Durations of a state that still holds: `for three months now`.
    fn lasting(&self, id: usize) -> Vec<Quantity> {
        let s = &self.memory.statements[id];
        s.quantities()
            .into_iter()
            .filter(|q| {
                let w = |i: usize| s.tokens.get(i).map_or("", |t| t.lower.as_str());
                let before = (1..=3).filter_map(|k| q.lo.checked_sub(k)).map(w);
                let open = before.into_iter().any(|v| {
                    matches!(
                        v,
                        "for" | "past" | "last" | "been" | "depuis" | "since" | "after"
                    )
                }) || matches!(w(q.hi), "now" | "maintenant");
                matches!(q.unit, Unit::Day | Unit::Week | Unit::Month | Unit::Year)
                    && !q.past
                    && open
            })
            .collect()
    }
    /// Best dated statements of an event, strongest first.
    fn anchors(&self, request: &str) -> Vec<Anchor> {
        let (terms, hits) = self.hits(request, Voice::User);
        let Some(top) = hits.first().filter(|h| h.score >= self.limits.event) else {
            return vec![];
        };
        let mut out: Vec<Anchor> = hits
            .iter()
            .filter(|h| {
                h.score >= (top.score - 0.2).max(self.limits.event)
                    && self.named(&terms, h.statement)
                    && !self.opposite(&terms, h.statement)
                    && !self.supposed(request, &terms, h.statement)
            })
            .take(8)
            .filter_map(|h| {
                // Prefer a sentence that itself dates the event among near equals.
                let (day, grain, dated) = self.day(h.statement, &terms, request)?;
                let score = h.score + if dated { 0.08 } else { 0. };
                Some(Anchor {
                    statement: h.statement,
                    day,
                    score,
                    grain,
                })
            })
            .collect();
        out.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then(a.statement.cmp(&b.statement))
        });
        out
    }
    fn event(&self, request: &str) -> Option<Anchor> {
        self.anchors(request).into_iter().next()
    }
    /// "I sent my file for the crane" and "I received my file for the pump":
    /// the second statement names another object than the first request.
    fn astray(&self, a: &str, b: &str, id: usize) -> bool {
        let (x, y) = (self.terms(a, Voice::User), self.terms(b, Voice::User));
        let shared = |l: &str| x.iter().any(|t| t.lemma == l) && y.iter().any(|t| t.lemma == l);
        let known = |l: &str| x.iter().chain(&y).any(|t| t.lemma == l);
        let t = &self.memory.statements[id].tokens;
        let link = |i: usize| {
            matches!(
                t[i].lower.as_str(),
                "for"
                    | "of"
                    | "from"
                    | "on"
                    | "off"
                    | "to"
                    | "pour"
                    | "de"
                    | "du"
                    | "des"
                    | "d"
                    | "sur"
                    | "au"
            )
        };
        (0..t.len())
            .filter(|&i| shared(lexicon::concept(&t[i].lemma)))
            .any(|i| {
                if i + 1 >= t.len() || !link(i + 1) {
                    return false;
                }
                let noun = t[i + 2..].iter().take(4).find(|t| !text::stop(&t.lower));
                noun.is_some_and(|n| {
                    !quantity::word(&n.lower)
                        && !n.lower.starts_with(|c: char| c.is_ascii_digit())
                        && calendar::month(&n.lower).is_none()
                        && !known(lexicon::concept(&n.lemma))
                })
            })
    }
    /// Another statement tells the same event, in the same words, on another
    /// day, and nothing says which one is right.
    fn contested(&self, a: &Anchor, request: &str) -> bool {
        let terms = self.terms(request, Voice::User);
        let words = |id: usize| -> BTreeSet<&str> {
            let s = &self.memory.statements[id];
            let dates = s.mentions();
            let free = |i: &usize| !dates.iter().any(|m| (m.lo..m.hi).contains(i));
            let kept = (0..s.tokens.len())
                .filter(free)
                .map(|i| s.tokens[i].lemma.as_str());
            kept.filter(|w| !w.bytes().any(|b| b.is_ascii_digit()))
                .collect()
        };
        if a.grain != Grain::Day || self.memory.statements[a.statement].mentions().is_empty() {
            return false;
        }
        let own = words(a.statement);
        let said = |id: usize, t: &Term| self.memory.turn(id).any(|k| self.memory.supports(k, t));
        terms
            .iter()
            .filter_map(|t| t.concept)
            .flat_map(|c| self.memory.with(c))
            .any(|i| {
                let s = &self.memory.statements[i];
                if i == a.statement || !s.user || s.question {
                    return false;
                }
                if self.corrects(i) || self.recalls(i) {
                    return false;
                }
                if terms.iter().any(|t| said(a.statement, t) && !said(i, t)) {
                    return false;
                }
                let other = words(i);
                let both = own.intersection(&other).count();
                5 * both >= 4 * (own.len() + other.len() - both)
                    && self
                        .day(i, &terms, request)
                        .is_some_and(|d| d.2 && d.1 == Grain::Day && d.0 != a.day)
            })
    }
    /// The day of an event once later corrections of its turn are read, with
    /// the statements that tell it. A withdrawn event has no day.
    fn current(&self, a: Anchor, request: &str) -> Option<(Anchor, Vec<usize>)> {
        let own = [a.statement];
        match self.revised(request, a.statement, &own, true) {
            None => Some((a, own.to_vec())),
            Some((_, true)) => self.refuse(),
            Some((id, false)) => {
                let terms = self.terms(request, Voice::User);
                match self.day(id, &terms, request) {
                    Some((day, Grain::Day, true)) => Some((
                        Anchor {
                            statement: id,
                            day,
                            grain: Grain::Day,
                            ..a
                        },
                        vec![a.statement, id],
                    )),
                    _ => self.refuse(),
                }
            }
        }
    }
    /// "How long since I ordered the turbine?" when the user only ever ordered
    /// a crane: the statement tells the action of the request about an object
    /// that the request does not name, and the requested one was never told.
    fn stranger(&self, request: &str, id: usize) -> bool {
        const ENGLISH: &[&str] = &["the", "my", "our", "a", "an"];
        const FRENCH: &[&str] = &[
            "le", "la", "l", "les", "du", "des", "un", "une", "mon", "ma", "mes", "notre", "nos",
            "au", "aux",
        ];
        let determiner = match text::french(request) {
            true => FRENCH,
            false => ENGLISH,
        };
        let Some(r) = self.reader else { return false };
        let q = text::tokenize(request);
        // "the repair of the motor": the first noun is the action.
        let word = |i: usize| q.get(i).map_or("", |t| t.lower.as_str());
        let object = |t: &Term| {
            (1..q.len()).any(|i| {
                word(i) == t.surface
                    && determiner.contains(&word(i - 1))
                    && !matches!(word(i), "avoir" | "être")
                    && !matches!(word(i + 1), "of" | "de" | "du" | "des" | "d")
            })
        };
        let terms = self.terms(request, Voice::User);
        let same = self.memory.session(id);
        let told = |t: &Term| same.iter().any(|&i| self.memory.supports(i, t));
        let objects: Vec<&Term> = terms.iter().filter(|t| object(t)).collect();
        let near = |t: &Term| {
            let m = r.senses.get(&t.surface);
            let s = &self.memory.statements[id].tokens;
            s.iter()
                .filter(|w| !text::stop(&w.lower))
                .any(|w| r.senses.get(&w.lower).similarity(&m) >= 0.5)
        };
        // In a memory of everything, the requested object is often told too,
        // but elsewhere.
        let elsewhere = |t: &Term| t.seen == 0. || self.limits.certainty > 0.;
        !objects.is_empty() && objects.iter().all(|t| elsewhere(t) && !told(t) && !near(t))
    }
    /// Two events of one question are described by two different statements.
    fn pair(&self, a: &str, b: &str, later: Option<bool>) -> Option<(Anchor, Anchor)> {
        let (x, mut y) = (self.anchors(a), self.anchors(b));
        let found = y.len();
        y.retain(|v| !self.astray(a, b, v.statement));
        if y.is_empty() && found > 0 {
            return self.refuse();
        }
        // "I took the belt off the winch" and "did I put it back": the second
        // statement about the same object repeats what the first one names.
        let object = self.terms(a, Voice::User);
        let object = object.get(1..).unwrap_or(&[]);
        let all: f32 = object.iter().map(|t| t.weight).sum();
        // "after we handed it in": the object is named by the other event.
        let other = Self::pronoun(a).then(|| self.terms(b, Voice::User));
        let other = other.unwrap_or_default();
        let whole: f32 = other.iter().map(|t| t.weight).sum();
        let mut best: Option<(f32, Anchor, Anchor)> = None;
        for u in &x {
            for v in &y {
                let mut score = u.score + v.score;
                let named = other
                    .iter()
                    .filter(|t| self.memory.supports(u.statement, t));
                score += 0.3 * named.map(|t| t.weight).sum::<f32>() / whole.max(1e-6);
                let kept = object
                    .iter()
                    .filter(|t| self.memory.supports(v.statement, t));
                score += 0.3 * kept.map(|t| t.weight).sum::<f32>() / all.max(1e-6);
                if u.statement == v.statement {
                    score -= 0.5;
                }
                if u.day == v.day {
                    score -= 0.1;
                }
                if later.is_some_and(|l| (v.day > u.day) != l) {
                    score -= 0.2;
                }
                if best.as_ref().is_none_or(|t| score > t.0) {
                    best = Some((score, *u, *v));
                }
            }
        }
        best.map(|v| (v.1, v.2))
    }
    fn pronoun(s: &str) -> bool {
        text::tokenize(s)
            .iter()
            .any(|t| matches!(t.lower.as_str(), "it" | "them" | "its" | "their" | "l"))
    }
    /// The request with the words that its pronoun stands for.
    fn whole(&self, a: &str, b: &str, id: usize) -> String {
        if !Self::pronoun(a) {
            return a.to_owned();
        }
        let named = self.terms(b, Voice::User);
        let named = named.iter().filter(|t| self.memory.supports(id, t));
        named.fold(a.to_owned(), |s, t| s + " " + &t.surface)
    }
    fn elapsed(a: i32, b: i32, unit: Unit) -> i64 {
        let n = (b - a).abs();
        i64::from(match unit {
            Unit::Week => (n + 3) / 7,
            Unit::Month => calendar::months(a, b),
            Unit::Year => (calendar::months(a, b) + 6) / 12,
            _ => n,
        })
    }
    fn interval(
        &self,
        p: &Plan,
        unit: Unit,
        a: &str,
        b: Option<&str>,
        later: Option<bool>,
    ) -> Option<Answer> {
        let (x, y) = match b {
            None => (self.event(a)?, None),
            Some("") => self.divided(a, p)?,
            Some(b) => self.pair(a, b, later).map(|v| (v.0, Some(v.1)))?,
        };
        if let (Some(y), Some(b)) = (y, b) {
            let reversed = later.is_some_and(|l| (y.day > x.day) != l && y.day != x.day);
            let (a, b) = (self.whole(a, b, x.statement), self.whole(b, a, y.statement));
            if reversed || self.contested(&x, &a) || self.contested(&y, &b) {
                return self.refuse();
            }
        }
        let whose = b.filter(|b| !b.is_empty()).unwrap_or(a);
        if self.stranger(a, x.statement) || y.is_some_and(|y| self.stranger(whose, y.statement)) {
            return self.refuse();
        }
        let (x, mut evidence) = self.current(x, a)?;
        let y = match y {
            Some(y) => {
                let (y, told) = self.current(y, whose)?;
                evidence.extend(told);
                Some(y)
            }
            None => None,
        };
        let end = match y {
            Some(y) => y.day,
            None => self.now?,
        };
        if unit == Unit::Day && y.is_some_and(|y| y.grain >= Grain::Month) {
            return None;
        }
        if end == x.day && y.is_some() {
            return None;
        }
        let n = Self::elapsed(x.day, end, unit);
        Some(Answer {
            text: quantity::render(n * 100, unit, p.french),
            evidence,
            operator: "interval",
        })
    }
    /// A delay asked in free words: "how many days was the crane on its way
    /// from the workshop to the site?". The two dated statements that together
    /// say most of the question bound it, if each one adds something.
    fn joint(&self, p: &Plan, unit: Unit, about: &str) -> Option<Answer> {
        let (terms, hits) = self.hits(about, Voice::User);
        let all: f32 = terms.iter().map(|t| t.weight).sum();
        let mut events = Vec::new();
        for h in hits.iter().take(24) {
            let id = h.statement;
            if !self.named(&terms, id) || self.supposed(about, &terms, id) {
                continue;
            }
            if let Some((day, Grain::Day, true)) = self.day(id, &terms, about) {
                let says = |t: &Term| self.memory.supports(id, t);
                let says: Vec<bool> = terms.iter().map(says).collect();
                events.push((id, day, says));
            }
        }
        let mut best: Option<(f32, usize, usize)> = None;
        for (i, x) in events.iter().enumerate() {
            for (j, y) in events.iter().enumerate().skip(i + 1) {
                let adds = |a: &[bool], b: &[bool]| a.iter().zip(b).any(|(a, b)| *a && !*b);
                let both = x.2.iter().zip(&y.2).any(|(a, b)| *a && *b);
                if x.1 == y.1 || !both || !adds(&x.2, &y.2) || !adds(&y.2, &x.2) {
                    continue;
                }
                let weight = |k: usize| {
                    let (a, b) = (x.2[k], y.2[k]);
                    terms[k].weight
                        * (f32::from(u8::from(a || b)) + 0.5 * f32::from(u8::from(a && b)))
                };
                let score = (0..terms.len()).map(weight).sum::<f32>() / all;
                if best.is_none_or(|b| score > b.0) {
                    best = Some((score, i, j));
                }
            }
        }
        let (score, i, j) = best?;
        let (x, y) = (&events[i], &events[j]);
        if score < 0.6 {
            return None;
        }
        Some(Answer {
            text: quantity::render(Self::elapsed(x.1, y.1, unit) * 100, unit, p.french),
            evidence: vec![x.0, y.0],
            operator: "interval",
        })
    }
    /// "Did I clean the tent before or after I dried it?"
    fn relation(&self, p: &Plan, a: &str, b: &str) -> Option<Answer> {
        let (x, y) = self.pair(a, b, None)?;
        if self.stranger(a, x.statement) || self.stranger(b, y.statement) {
            return self.refuse();
        }
        let ((x, mut evidence), (y, told)) = (self.current(x, a)?, self.current(y, b)?);
        evidence.extend(told);
        if x.day == y.day || x.statement == y.statement {
            return None;
        }
        let text = match (x.day < y.day, p.french) {
            (true, false) => "before",
            (false, false) => "after",
            (true, true) => "avant",
            (false, true) => "après",
        };
        Some(Answer {
            text: text.to_owned(),
            evidence,
            operator: "relation",
        })
    }
    /// `between X and Y` where X or Y itself contains a conjunction. Keep the
    /// boundary with the best supported weaker side.
    fn divided(&self, s: &str, p: &Plan) -> Option<(Anchor, Option<Anchor>)> {
        let low = s.to_lowercase();
        let words: &[&str] = if p.french {
            &[
                " et ",
                " après ",
                " avant ",
                " pour ",
                " depuis ",
                " jusqu’à ",
            ]
        } else {
            &[
                " and ", " after ", " before ", " to ", " until ", " since ", " for ", " from ",
            ]
        };
        let cuts = words.iter().flat_map(|w| low.match_indices(w));
        let mut best: Option<(f32, Anchor, Anchor)> = None;
        for (i, word) in cuts {
            let (Some(l), Some(r)) = (s.get(..i), s.get(i + word.len()..)) else {
                continue;
            };
            if let Some((x, y)) = self.pair(l, r, None) {
                let score = x.score.min(y.score);
                if x.statement != y.statement && best.as_ref().is_none_or(|b| score > b.0) {
                    best = Some((score, x, y));
                }
            }
        }
        best.map(|(_, x, y)| (x, Some(y)))
    }
    fn since(&self, p: &Plan, state: &str, at: Option<&str>) -> Option<Answer> {
        let (terms, hits) = self.hits(state, Voice::User);
        let top = hits.first().filter(|h| h.score >= self.limits.value)?;
        let hits: Vec<Hit> = hits
            .iter()
            .copied()
            .filter(|h| self.named(&terms, h.statement))
            .collect();
        let near: Vec<&Hit> = hits
            .iter()
            .take_while(|h| h.score >= top.score * self.limits.revision)
            .take(24)
            .collect();
        let mut found: Vec<(usize, Quantity)> = near
            .iter()
            .flat_map(|h| {
                self.lasting(h.statement)
                    .into_iter()
                    .map(|q| (h.statement, q))
            })
            .collect();
        let key = |v: &(usize, Quantity)| (self.memory.statements[v.0].day, v.0);
        found.sort_by_key(key);
        if p.version == Version::Latest {
            found.reverse();
        }
        let Some(at) = at else {
            let (id, q) = found.into_iter().next()?;
            return Some(Answer {
                text: spoken(&q, p.french),
                evidence: vec![id],
                operator: "duration",
            });
        };
        let end = self
            .anchors(at)
            .into_iter()
            .find(|e| found.first().is_none_or(|f| f.0 != e.statement))?;
        // The second event can be the beginning of another state.
        let later = self.lasting(end.statement).into_iter().next();
        let (statement, unit, start, whole) = match found.into_iter().next() {
            Some((id, q)) => {
                if let Some(o) = later.filter(|o| {
                    self.memory.statements[id].day.is_some()
                        && length(o).zip(length(&q)).is_some_and(|(a, b)| a < b)
                }) {
                    let months = |q: &Quantity| match q.unit {
                        Unit::Month => Some(q.hundredths / 100),
                        Unit::Year => Some(q.hundredths * 12 / 100),
                        _ => None,
                    };
                    if let (Some(a), Some(b)) = (months(&q), months(&o)) {
                        let d = Quantity {
                            hundredths: (a - b) * 100,
                            unit: Unit::Month,
                            compound: q.compound || o.compound || a - b >= 24,
                            ..q
                        };
                        return Some(Answer {
                            text: spoken(&d, p.french),
                            evidence: vec![id, end.statement],
                            operator: "since",
                        });
                    }
                }
                (
                    id,
                    q.unit,
                    self.memory.statements[id].day? - length(&q)?,
                    true,
                )
            }
            None => (
                top.statement,
                Unit::Day,
                self.day(top.statement, &terms, state)?.0,
                false,
            ),
        };
        let n = end.day - start;
        if n <= 0 {
            return None;
        }
        let unit = match n {
            _ if whole => unit,
            1..=6 => Unit::Day,
            7..=55 => Unit::Week,
            _ => Unit::Month,
        };
        let n = Self::elapsed(start, end.day, unit).max(1);
        Some(Answer {
            text: quantity::render(n * 100, unit, p.french),
            evidence: vec![statement, end.statement],
            operator: "since",
        })
    }
    fn choice(&self, p: &Plan, options: &[String], context: &str, last: bool) -> Option<Answer> {
        let mut found: Vec<Vec<Anchor>> = Vec::new();
        for o in options {
            // The predicate of the question helps to select the right mention.
            let direct = self.anchors(o);
            let floor = direct.first()?.score - 0.1;
            let framed = self.anchors(&format!("{o} {context}"));
            let known = self.terms(o, Voice::User);
            let mut v: Vec<Anchor> = framed
                .into_iter()
                .filter(|f| {
                    let own = self.memory.search(&known, Voice::User);
                    own.iter()
                        .any(|h| h.statement == f.statement && h.score >= floor)
                })
                .collect();
            v.extend(direct);
            if let Some(m) = p.period {
                let inside: Vec<Anchor> = v
                    .iter()
                    .copied()
                    .filter(|a| overlaps(&m, a.day, a.grain))
                    .collect();
                if !inside.is_empty() {
                    v = inside;
                }
            }
            found.push(v);
        }
        let mut pairs = found
            .first()?
            .iter()
            .take(4)
            .flat_map(|a| found[1].iter().take(4).map(move |b| (a, b)));
        let (a, b) = pairs.find(|(a, b)| a.day != b.day && a.statement != b.statement)?;
        let k = usize::from((b.day < a.day) != last);
        Some(Answer {
            text: strip_article(&options[k]),
            evidence: vec![a.statement, b.statement],
            operator: "choice",
        })
    }
    fn order(&self, events: &[String], fr: bool) -> Option<Answer> {
        let mut found = Vec::new();
        for e in events {
            let request = e.trim_matches(['\'', '"']);
            found.push((self.event(request)?, request));
        }
        found.sort_by_key(|f| f.0.day);
        if found.windows(2).any(|w| w[0].0.day == w[1].0.day) {
            return None;
        }
        let words = if fr {
            ["D’abord", "puis", "enfin"]
        } else {
            ["First", "then", "finally"]
        };
        let n = found.len();
        let text = found
            .iter()
            .enumerate()
            .map(|(i, (_, s))| {
                let s = s.strip_prefix("the day ").unwrap_or(s);
                format!(
                    "{}, {s}",
                    words[if i == 0 {
                        0
                    } else {
                        1 + usize::from(i + 1 == n)
                    }]
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        Some(Answer {
            text,
            evidence: found.iter().map(|f| f.0.statement).collect(),
            operator: "order",
        })
    }

    /// Does an observed quantity have the type that the question requests?
    fn typed(q: &Quantity, unit: Option<Unit>) -> bool {
        match unit {
            Some(u) if u.money() => q.unit.money(),
            Some(Unit::Minute) => q.unit.duration(),
            // "The weight of": the answer keeps the unit of the statement.
            Some(Unit::Weight) => matches!(q.unit, Unit::Weight | Unit::Kilogram),
            Some(Unit::Count) => q.unit == Unit::Count,
            Some(u) => q.unit == u,
            None => true,
        }
    }
    /// Agreement of a counted noun phrase with the requested one. `32` alone
    /// refers to a noun already introduced in the sentence.
    fn agreement(&self, id: usize, q: &Quantity, noun: &[String]) -> f32 {
        if q.unit != Unit::Count || noun.is_empty() {
            return 1.;
        }
        let same = |w: &String| noun.iter().any(|n| n == lexicon::concept(w));
        let n = q.noun.iter().filter(|w| same(w)).count();
        let head = q
            .noun
            .iter()
            .any(|w| noun.last().is_some_and(|n| n == lexicon::concept(w)));
        if head || (n > 0 && noun.len() == 1) {
            return (n as f32 / noun.len() as f32).min(1.);
        }
        let bare = q
            .noun
            .iter()
            .take(2)
            .all(|w| text::stop(w) || lexicon::empty(w));
        let near = self.memory.statements[id].tokens[..q.lo]
            .iter()
            .any(|t| same(&t.lemma));
        if bare && near {
            0.6
        } else {
            0.
        }
    }
    /// The best typed occurrence inside one statement: noun phrase first, then
    /// distance to the requested words.
    fn observed(
        &self,
        id: usize,
        terms: &[Term],
        unit: Option<Unit>,
        noun: &[String],
    ) -> Option<(Quantity, usize)> {
        let s = &self.memory.statements[id];
        let places = self.places(id, terms);
        // The 18 of "March 18" counts nothing.
        let dates = s.mentions();
        let dated = |q: &Quantity| {
            q.unit == Unit::Count
                && dates
                    .iter()
                    .any(|m| m.grain == Grain::Day && m.lo <= q.lo && q.hi <= m.hi)
        };
        s.quantities()
            .into_iter()
            .filter(|q| !dated(q))
            .filter(|q| Self::typed(q, unit) && !(q.past && unit != Some(Unit::Month)))
            .filter_map(|q| {
                let a = self.agreement(id, &q, noun);
                let mut d = places
                    .iter()
                    .map(|&p| {
                        if p < q.lo {
                            q.lo - p
                        } else {
                            p.saturating_sub(q.hi)
                        }
                    })
                    .min()
                    .unwrap_or(40);
                // `bringing my total to 200 points` states the current value.
                let total = (1..=4)
                    .filter_map(|k| q.lo.checked_sub(k))
                    .any(|k| s.tokens[k].lower == "total");
                if total {
                    d = 0;
                }
                (a > 0.).then_some((q, d, a + f32::from(u8::from(total))))
            })
            .min_by(|x, y| y.2.total_cmp(&x.2).then(x.1.cmp(&y.1)))
            .map(|v| (v.0, v.1))
    }
    fn within(&self, p: &Plan, id: usize, terms: &[Term]) -> bool {
        let Some(m) = p.period else { return true };
        self.day(id, terms, "")
            .is_some_and(|(day, grain, _)| overlaps(&m, day, grain))
    }
    /// Typed observations of a request, best first. The learned reader rates
    /// each number in its sentence; the memory rates the sentence.
    fn observations(
        &self,
        p: &Plan,
        unit: Option<Unit>,
        noun: &[String],
        about: &str,
    ) -> Vec<Seen> {
        let (terms, hits) = self.hits(about, p.voice);
        let mut found = Vec::new();
        for h in hits
            .iter()
            .filter(|h| h.score >= self.limits.value * 0.7)
            .take(200)
        {
            if !self.named(&terms, h.statement) || self.supposed(about, &terms, h.statement) {
                continue;
            }
            if let Some((q, d)) = self.observed(h.statement, &terms, unit, noun) {
                let near = 0.12 * (-(d as f32) / 8.).exp();
                let period = if self.within(p, h.statement, &terms) {
                    0.05
                } else {
                    0.
                };
                let base = h.score + near + period;
                found.push(Seen {
                    value: q,
                    statement: h.statement,
                    support: h.score,
                    score: base,
                });
            }
            // `I mentor Alex. He's just 21.` The next sentence continues.
            if let Some(id) = self.sequel(h.statement) {
                let new = !hits.iter().any(|o| o.statement == id);
                if let Some((q, _)) = self.observed(id, &terms, unit, noun).filter(|_| new) {
                    let score = h.score * 0.8;
                    found.push(Seen {
                        value: q,
                        statement: id,
                        support: score,
                        score,
                    });
                }
            }
        }
        if let Some(r) = self.reader {
            let question = Question::new(about, &r.senses);
            let pool: Vec<Sentence> = found
                .iter()
                .map(|f| {
                    let s = &self.memory.statements[f.statement];
                    Sentence::new(&s.tokens, &s.text, &r.senses)
                })
                .collect();
            let cover: Vec<f32> = pool.iter().map(|s| question.cover(s, &r.senses)).collect();
            let top = cover.iter().copied().fold(0., f32::max);
            for (i, f) in found.iter_mut().enumerate() {
                let place = Place {
                    cover: cover[i],
                    gap: top - cover[i],
                };
                let rate = r.rate(&question, &pool[i], place, f.value.lo, f.value.hi);
                f.score += rate * 0.02;
            }
        }
        found.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then(a.statement.cmp(&b.statement))
        });
        found
    }
    fn value(
        &self,
        p: &Plan,
        unit: Option<Unit>,
        noun: &[String],
        about: &str,
    ) -> Option<(Quantity, usize, Vec<usize>)> {
        let mut found = self.observations(p, unit, noun, about);
        // "Last month": an observation of that very period, else one near its
        // bounds, else an earlier one that still held. A later one says nothing.
        if let Some(m) = p.period {
            let terms = self.terms(about, p.voice);
            let end = period_end(&m);
            let when = |f: &Seen| self.day(f.statement, &terms, "");
            let exact = |f: &Seen| when(f).is_some_and(|d| (m.day..end).contains(&d.0));
            // Bounds are loose for "two weeks ago" and for "in the spring".
            let loose =
                |d: (i32, Grain, bool)| d.0 < end || d.1 > Grain::Day || m.grain <= Grain::Week;
            let near = |f: &Seen| self.within(p, f.statement, &terms) && when(f).is_some_and(loose);
            if found.iter().any(exact) {
                found.retain(exact);
            } else if found.iter().any(near) {
                found.retain(near);
            } else {
                found.retain(|f| when(f).is_none_or(|d| d.0 < m.day));
            }
        }
        let top = found.first()?.score;
        // A state is revised by a later observation of the same type, even when
        // that observation repeats fewer words of the question.
        found.retain(|f| {
            f.score >= (top * self.limits.revision).min(top - 0.12)
                && f.support >= self.limits.value
        });
        let key = |f: &Seen| (self.memory.statements[f.statement].day, f.statement);
        let equal = found.clone();
        let best = match p.version {
            Version::Latest => found.into_iter().max_by_key(key),
            Version::Earliest => found.into_iter().min_by_key(key),
        }?;
        // Two counts of the same thing on the same day cannot both hold.
        let day = |f: &Seen| self.memory.statements[f.statement].day;
        if best.value.unit == Unit::Count
            && !noun.is_empty()
            && equal.iter().any(|f| {
                f.statement != best.statement
                    && day(f).is_some()
                    && day(f) == day(&best)
                    && f.value.hundredths != best.value.hundredths
                    && f.value.noun == best.value.noun
                    && (f.support - best.support).abs() < 0.02
            })
        {
            return self.refuse();
        }
        let mut value = best.value;
        let mut added = Vec::new();
        // `I just added a new coin` after `I have 37 coins` makes 38.
        if p.version == Version::Latest && value.unit == Unit::Count && noun.len() < 4 {
            added = self.additions(best.statement, noun);
            value.hundredths = value.hundredths.checked_add(100 * added.len() as i64)?;
        }
        Some((value, best.statement, added))
    }
    /// Single additions to a collection recorded after its last count, one
    /// statement for each session that tells one.
    fn additions(&self, id: usize, noun: &[String]) -> Vec<usize> {
        let m = self.memory;
        let Some(head) = noun.last() else {
            return vec![];
        };
        let from = (m.statements[id].day, id);
        let mut told: Vec<usize> = Vec::new();
        for (i, s) in m.statements.iter().enumerate() {
            if !s.user
                || s.question
                || s.intention
                || (s.day, i) <= from
                || s.turn == m.statements[id].turn
            {
                continue;
            }
            let c = |k: usize| s.tokens.get(k).map_or("", |t| lexicon::concept(&t.lemma));
            let w = |k: usize| s.tokens.get(k).map_or("", |t| t.lower.as_str());
            let added = (0..s.tokens.len()).any(|k| {
                w(k) == "added"
                    && (1..=2).any(|a| matches!(w(k + a), "a" | "another" | "new"))
                    && (2..=5).any(|a| c(k + a) == head)
            });
            let same = noun
                .iter()
                .all(|n| s.tokens.iter().any(|t| lexicon::concept(&t.lemma) == n));
            let known = |&k: &usize| m.statements[k].session == s.session;
            if added && same && !told.iter().any(known) {
                told.push(i);
            }
        }
        told
    }
    fn combine(
        &self,
        p: &Plan,
        unit: Option<Unit>,
        parts: &[String],
        subtract: bool,
    ) -> Option<Answer> {
        let mut found: Vec<(Quantity, usize)> = Vec::new();
        for s in parts {
            // Without a counted noun nothing is added to the observation.
            let (q, id, _) = self.value(p, unit, &[], s)?;
            let v = (q, id);
            // The same observation cannot stand for two different objects.
            if found.iter().any(|f| f.1 == v.1 && f.0 == v.0) {
                return None;
            }
            found.push(v);
        }
        let u = found.first()?.0.unit;
        if found.iter().any(|f| f.0.unit != u) || found.len() < 2 {
            return None;
        }
        let n = if subtract {
            (found[0].0.hundredths - found[1].0.hundredths).abs()
        } else {
            found
                .iter()
                .try_fold(0i64, |a, f| a.checked_add(f.0.hundredths))?
        };
        Some(Answer {
            text: quantity::render(n, u, p.french),
            evidence: found.iter().map(|f| f.1).collect(),
            operator: if subtract { "difference" } else { "sum" },
        })
    }
    /// Repeated mentions of one observation are counted once: same value and
    /// at least one further shared content word outside the request.
    /// `each`: only complete descriptions, on different days.
    fn total(&self, p: &Plan, unit: Unit, about: &str, each: bool) -> Option<Answer> {
        let (terms, hits) = self.hits(about, Voice::User);
        let top = hits.first()?.score;
        let full = hits.iter().map(|h| h.own).fold(0., f32::max);
        let full = if each { full.max(0.4) - 0.01 } else { 0.99 };
        let collect = |strict: bool| {
            let mut kept: Vec<(Quantity, usize)> = Vec::new();
            for h in hits
                .iter()
                .filter(|h| h.score >= (top * 0.55).max(0.25) && (!strict || h.own > full))
                .take(60)
            {
                let s = &self.memory.statements[h.statement];
                if s.intention || !self.within(p, h.statement, &terms) {
                    continue;
                }
                let Some((q, d)) = self.observed(h.statement, &terms, Some(unit), &[]) else {
                    continue;
                };
                if d > 14 {
                    continue;
                }
                let twin = kept.iter().any(|(k, id)| {
                    k.hundredths == q.hundredths && self.memory.statements[*id].session == s.session
                });
                if !twin {
                    kept.push((q, h.statement));
                }
            }
            kept
        };
        // Two complete descriptions leave the approximate ones out.
        let mut kept = collect(true);
        if each {
            let day = |k: &(Quantity, usize)| self.memory.statements[k.1].day;
            let days: BTreeSet<Option<i32>> = kept.iter().map(day).collect();
            if days.len() < kept.len() {
                return None;
            }
        } else if kept.len() < 2 {
            kept = collect(false);
        }
        if !(2..=6).contains(&kept.len()) {
            return None;
        }
        let u = kept[0].0.unit;
        if kept.iter().any(|k| k.0.unit != u) {
            return None;
        }
        let n = kept
            .iter()
            .try_fold(0i64, |a, k| a.checked_add(k.0.hundredths))?;
        Some(Answer {
            text: quantity::render(n, u, p.french),
            evidence: kept.iter().map(|k| k.1).collect(),
            operator: "total",
        })
    }
    fn gap(&self, p: &Plan, unit: Unit, noun: &[String], about: &str) -> Option<Answer> {
        let found = self.observations(p, Some(unit), noun, about);
        let first = found.first().filter(|f| f.support >= self.limits.value)?;
        let other = found.iter().find(|f| {
            f.statement != first.statement
                && f.value.unit == first.value.unit
                && f.value.hundredths != first.value.hundredths
                && f.score >= first.score * self.limits.revision
        })?;
        let n = (first.value.hundredths - other.value.hundredths).abs();
        Some(Answer {
            text: quantity::render(n, first.value.unit, p.french),
            evidence: vec![first.statement, other.statement],
            operator: "gap",
        })
    }
    /// First and last observation of the same counted noun, in time order.
    fn change(&self, p: &Plan, noun: &[String], about: &str, down: bool) -> Option<Answer> {
        let found = self.observations(p, Some(Unit::Count), noun, about);
        let top = found.first()?.support;
        let key = |f: &&Seen| (self.memory.statements[f.statement].day, f.statement);
        let good = || found.iter().filter(|f| f.support >= top - 0.2);
        let (a, b) = (good().min_by_key(key)?, good().max_by_key(key)?);
        let n = b.value.hundredths - a.value.hundredths;
        let n = if down { -n } else { n };
        if a.statement == b.statement || n <= 0 {
            return None;
        }
        let mut evidence = vec![a.statement, b.statement];
        evidence.extend(self.rule(
            about,
            noun,
            &[&["subtract", "soustraire", "difference", "différence"]],
        ));
        Some(Answer {
            text: quantity::render(n, Unit::Count, p.french),
            evidence,
            operator: "change",
        })
    }
    /// The three FMEA notes of one item, each in its latest statement.
    fn risk(&self, about: &str) -> Option<Answer> {
        const NOTES: [&[&str]; 3] = [
            &["severity", "gravité"],
            &["occurrence", "frequency", "fréquence", "probabilité"],
            &["detection", "détection", "detectability", "détectabilité"],
        ];
        let (terms, hits) = self.hits(about, Voice::User);
        let mut n = 1i64;
        let mut evidence = Vec::new();
        for names in NOTES {
            let (id, v) = hits
                .iter()
                .filter(|h| terms.iter().all(|t| self.memory.supports(h.statement, t)))
                .filter_map(|h| {
                    let s = &self.memory.statements[h.statement];
                    let any = |w: &str| NOTES.iter().any(|n| n.contains(&w));
                    let note = |i: usize| {
                        s.tokens[i + 1..]
                            .iter()
                            .take_while(|t| !any(&t.lower))
                            .take(16)
                            .find_map(|t| t.lower.parse::<i64>().ok())
                            .filter(|v| (1..=10).contains(v))
                    };
                    let v = (0..s.tokens.len())
                        .filter(|&i| names.contains(&s.tokens[i].lower.as_str()))
                        .find_map(note)?;
                    Some((h.statement, v))
                })
                .max_by_key(|v| (self.memory.statements[v.0].day, v.0))?;
            n *= v;
            evidence.push(id);
        }
        evidence.extend(self.rule(about, &[], &NOTES));
        Some(Answer {
            text: n.to_string(),
            evidence,
            operator: "risk",
        })
    }
    /// The method, when the memory states it for this subject, is cited too.
    fn rule(&self, about: &str, noun: &[String], words: &[&[&str]]) -> Option<usize> {
        let (terms, hits) = self.hits(about, Voice::User);
        hits.iter().map(|h| h.statement).find(|&i| {
            let s = &self.memory.statements[i];
            terms
                .iter()
                .all(|t| noun.contains(&t.lemma) || self.memory.supports(i, t))
                && s.quantities().is_empty()
                && words
                    .iter()
                    .all(|w| s.tokens.iter().any(|t| w.contains(&t.lower.as_str())))
        })
    }
    fn share(&self, p: &Plan, about: &str) -> Option<Answer> {
        let rate = self
            .observations(p, Some(Unit::Percent), &[], about)
            .into_iter()
            .next()?;
        let amount = self
            .observations(p, Some(Unit::Dollar), &[], about)
            .into_iter()
            .next()?;
        let n = rate.value.hundredths.checked_mul(amount.value.hundredths)? / 10_000;
        Some(Answer {
            text: quantity::render(n, amount.value.unit, p.french),
            evidence: vec![rate.statement, amount.statement],
            operator: "share",
        })
    }
    /// Ages stated by the user about themself, latest first.
    fn own_age(&self) -> Option<(i64, usize)> {
        let m = self.memory;
        (0..m.statements.len())
            .rev()
            .filter(|&i| m.statements[i].user)
            .filter_map(|i| {
                let s = &m.statements[i];
                let q = s.quantities().into_iter().find(|q| q.unit == Unit::Age)?;
                let w = |k: usize| {
                    q.lo.checked_sub(k)
                        .and_then(|i| s.tokens.get(i))
                        .map_or("", |t| t.lower.as_str())
                };
                let me = (1..=4).any(|k| matches!(w(k), "i" | "j" | "as"))
                    && !(1..=3).any(|k| matches!(w(k), "at" | "when" | "was"));
                me.then_some((s.day, i, q.hundredths / 100))
            })
            .max_by_key(|v| (v.0, v.1))
            .map(|v| (v.2, v.1))
    }
    fn age(&self, at: Option<&str>, older: bool) -> Option<Answer> {
        let (me, id) = self.own_age()?;
        let at = at?;
        let (terms, hits) = self.hits(at, Voice::User);
        let top = hits
            .first()
            .filter(|h| h.score >= self.limits.value && self.grounded(&terms, h))?;
        let aged = hits
            .iter()
            .take_while(|h| h.score >= top.score * self.limits.revision)
            .flat_map(|h| std::iter::once(h.statement).chain(self.sequel(h.statement)))
            .find_map(|i| {
                let q = self.memory.statements[i]
                    .quantities()
                    .into_iter()
                    .find(|q| q.unit == Unit::Age)?;
                (i != id).then_some((q.hundredths / 100, i))
            });
        let born = terms
            .iter()
            .any(|t| matches!(t.lemma.as_str(), "born" | "birth" | "né" | "naissanc"));
        let (n, other) = match aged {
            Some((n, i)) if older || born => ((me - n).abs(), i),
            Some((n, i)) => (n, i),
            None => {
                let s = &self.memory.statements[top.statement];
                let next = s.tokens.windows(2).any(|w| {
                    matches!(
                        (w[0].lower.as_str(), w[1].lower.as_str()),
                        ("next", "year") | ("année", "prochaine")
                    )
                });
                let years = match self.day(top.statement, &terms, at) {
                    _ if next => 1,
                    Some((d, _, _)) => -i64::from(calendar::months(d, self.now?) / 12),
                    None => return None,
                };
                (if older { years.abs() } else { me + years }, top.statement)
            }
        };
        Some(Answer {
            text: n.to_string(),
            evidence: vec![id, other],
            operator: "age",
        })
    }
    fn weekday(&self, p: &Plan, about: &str) -> Option<Answer> {
        let (terms, hits) = self.hits(about, p.voice);
        let top = hits
            .first()
            .filter(|h| h.score >= self.limits.value && self.grounded(&terms, h))?
            .score;
        let mut found: Vec<(Option<i32>, usize, i32)> = Vec::new();
        for h in hits
            .iter()
            .take_while(|h| h.score >= top * self.limits.revision)
            .take(40)
        {
            let s = &self.memory.statements[h.statement];
            let places = self.places(h.statement, &terms);
            let d = s
                .tokens
                .iter()
                .enumerate()
                .filter_map(|(i, t)| Some((calendar::week_day(&t.lower)?, i)))
                .min_by_key(|(_, i)| places.iter().map(|p| p.abs_diff(*i)).min());
            found.extend(d.map(|(d, _)| (s.day, h.statement, d)));
        }
        let best = match p.version {
            Version::Latest => found.into_iter().max(),
            Version::Earliest => found.into_iter().min(),
        }?;
        const FR: [&str; 7] = [
            "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche",
        ];
        const EN: [&str; 7] = [
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
            "Sunday",
        ];
        let name = if p.french { FR } else { EN }[best.2 as usize];
        Some(Answer {
            text: name.to_owned(),
            evidence: vec![best.1],
            operator: "weekday",
        })
    }
    /// Entry of a numbered list given in the best supported turn.
    fn item(&self, p: &Plan, index: Option<u32>, about: &str) -> Option<Answer> {
        let (_, hits) = self.hits(about, p.voice);
        let number = |id: usize| -> Option<u32> {
            let s = &self.memory.statements[id];
            let n = s.text.bytes().take_while(u8::is_ascii_digit).count();
            (n > 0 && s.text[n..].starts_with(['.', ')'])).then(|| s.text[..n].parse().ok())?
        };
        let mut seen = Vec::new();
        for h in hits.iter().take(60) {
            let turn = self.memory.turn(h.statement);
            if h.score < self.limits.span || seen.contains(&turn.start) {
                continue;
            }
            seen.push(turn.start);
            let items: Vec<(u32, usize)> = turn.filter_map(|i| Some((number(i)?, i))).collect();
            let found = match index {
                Some(k) => items.iter().find(|v| v.0 == k),
                None => items.last().filter(|_| items.len() > 1),
            };
            let Some(&(_, id)) = found else { continue };
            let s = &self.memory.statements[id].text;
            let body = s.split_once(['.', ')'])?.1.trim();
            let end = [": ", " - ", " \u{2013} ", " (", "**:", ". "]
                .iter()
                .filter_map(|e| body.find(e))
                .min();
            let text = body[..end.unwrap_or(body.len())].trim_matches(['*', ' ', '"', '.', ':']);
            if text.is_empty() || text.len() > 160 {
                return None;
            }
            return Some(Answer {
                text: text.to_owned(),
                evidence: vec![id],
                operator: "item",
            });
        }
        None
    }
    /// Distinct observations of one description. The kind relation finds the
    /// members (`earrings` for `jewelry`); modifiers, names and dates separate
    /// them; repeated mentions of one member are one observation.
    fn count(&self, p: &Plan, noun: &[String], about: &str) -> Option<Answer> {
        let terms = self.terms(about, Voice::User);
        // `museums or galleries` asks for the members of both kinds.
        let last = noun.last()?;
        let either = [" or ", " ou "]
            .iter()
            .any(|w| about.to_lowercase().contains(w))
            && noun.len() == 2;
        let heads: Vec<u32> = noun
            .iter()
            .filter(|n| either || *n == last)
            .map(|n| key(n) as u32)
            .collect();
        let rest: Vec<&Term> = terms.iter().filter(|t| !noun.contains(&t.lemma)).collect();
        let gains = rest
            .iter()
            .any(|t| matches!(t.lemma.as_str(), "buy" | "receiv" | "acquir" | "collect"));
        struct Member {
            kind: u32,
            exact: bool,
            marks: Vec<String>,
            session: u64,
            day: Option<i32>,
            statement: usize,
        }
        let mut found: Vec<Member> = Vec::new();
        for (id, s) in self.memory.statements.iter().enumerate() {
            if !s.user || s.question || s.intention || !self.within(p, id, &terms) {
                continue;
            }
            let word = |k: usize| s.tokens.get(k).map_or("", |t| t.lower.as_str());
            let gained = gains
                && (0..s.tokens.len()).any(|k| {
                    matches!(
                        word(k),
                        "got" | "bought" | "received" | "acquired" | "gift" | "picked"
                    )
                });
            let acts =
                rest.is_empty() || gained || rest.iter().any(|t| self.memory.supports(id, t));
            if !acts {
                continue;
            }
            for (i, t) in s.tokens.iter().enumerate() {
                let c = key(lexicon::concept(&t.lemma)) as u32;
                let exact = heads.contains(&c);
                let member = exact
                    || self
                        .reader
                        .is_some_and(|r| heads.iter().any(|h| r.kinds.is_a(c, *h)));
                if !member || text::stop(&t.lower) || quantity::word(&t.lower) {
                    continue;
                }
                let mut marks: Vec<String> = (1..=3)
                    .map_while(|k| i.checked_sub(k))
                    .take_while(|&k| !text::stop(word(k)) && word(k).len() > 1)
                    .map(|k| s.tokens[k].lemma.clone())
                    .collect();
                marks.extend(
                    s.tokens[i + 1..]
                        .iter()
                        .take(4)
                        .filter(|t| t.capital && t.lower.len() > 1)
                        .map(|t| t.lemma.clone()),
                );
                let day = self.day(id, &terms, about).filter(|d| d.2).map(|d| d.0);
                let same = found.iter_mut().find(|m| {
                    let apart = matches!((m.day, day), (Some(a), Some(b)) if (a - b).abs() > 3);
                    let shared = marks.iter().any(|x| m.marks.contains(x));
                    let bare = marks.is_empty() || m.marks.is_empty();
                    m.kind == c
                        && (shared
                            || (bare && !apart)
                            || (m.session == s.session && exact && !apart))
                });
                match same {
                    Some(m) => m.marks.extend(marks),
                    None => found.push(Member {
                        kind: c,
                        exact,
                        marks,
                        session: s.session,
                        day,
                        statement: id,
                    }),
                }
            }
        }
        // `my jewelry` names the collection when its members are known.
        if found.iter().any(|m| !m.exact) {
            found.retain(|m| !m.exact || !m.marks.is_empty());
        }
        // Every member needs an identity: a modifier, a name or a date.
        let known = found.iter().all(|m| !m.marks.is_empty() || m.day.is_some());
        if !(2..=9).contains(&found.len()) || !known {
            return None;
        }
        Some(Answer {
            text: found.len().to_string(),
            evidence: found.iter().map(|m| m.statement).collect(),
            operator: "count",
        })
    }
    /// When the user said an expression, which is not when the event that the
    /// sentence tells took place. Several days need "first" or "last".
    fn mention(&self, phrase: &str, last: Option<bool>) -> Option<Answer> {
        let words =
            |t: &[text::Token]| -> Vec<String> { t.iter().map(|t| t.lower.clone()).collect() };
        let said = words(&text::tokenize(phrase));
        let m = &self.memory.statements;
        let days: Vec<(i32, usize)> = (0..m.len())
            .filter(|&i| m[i].user && !said.is_empty())
            .filter(|&i| words(&m[i].tokens).windows(said.len()).any(|w| w == said))
            .filter_map(|i| Some((m[i].day?, i)))
            .collect();
        let (first, end) = (days.iter().min()?, days.iter().max()?);
        let (day, id) = match last {
            None if first.0 != end.0 => return self.refuse(),
            Some(true) => end,
            _ => first,
        };
        Some(Answer {
            text: calendar::iso(*day),
            evidence: vec![*id],
            operator: "mention",
        })
    }
    /// The action of "when did Ana return the tent?", unless it is a light one.
    fn action(&self, p: &Plan) -> Option<Term> {
        const LIGHT: &[&str] = &[
            "be", "have", "do", "go", "get", "make", "take", "see", "come", "give", "start",
            "begin", "finish", "happen", "être", "avoir", "faire", "aller", "prendre", "voir",
            "venir", "avait", "lieu", "eu",
        ];
        // After a pronoun or a name the verb is next; else the parser finds it.
        let t = text::tokenize(&p.request);
        let help = |w: &str| matches!(w, "did" | "do" | "does" | "ai" | "avons" | "a" | "ont");
        let who = |w: &text::Token| {
            w.capital
                || matches!(
                    w.lower.as_str(),
                    "i" | "we" | "he" | "she" | "they" | "je" | "nous" | "il" | "elle" | "on" | "t"
                )
        };
        let i = t.iter().position(|w| help(&w.lower));
        // "do you remember the day when I signed": the last subject counts.
        let i = i.filter(|&i| t.get(i + 1).is_some_and(who) || i > 0 && who(&t[i - 1]));
        let next = i.and_then(|i| t[i + 1..].iter().find(|w| !who(w)));
        let direct = |w: &text::Token| {
            matches!(
                w.lower.as_str(),
                "when" | "what" | "which" | "on" | "quand" | "quel" | "à"
            )
        };
        if next.is_none() && !t.first().is_some_and(direct) {
            return None;
        }
        let r = self.reader?;
        let syntax = self.syntax?;
        let q = match self.memory.analysis {
            Some(a)
                if std::ptr::eq(syntax, &a.engine.syntax) && std::ptr::eq(r, &a.engine.reader) =>
            {
                a.parse(&p.request, p.french)
            }
            _ => Parsed::new(&p.request, p.french, syntax, &r.senses, &r.kinds),
        };
        let main = || {
            let fact = q.facts().into_iter().find(|f| f.main)?;
            Some(q.nodes[fact.verb].word.lower.clone())
        };
        let verb = next.map(|w| w.lower.clone()).or_else(main)?;
        let light = |w: &&str| **w == verb || text::lemma(w) == text::lemma(&verb);
        if LIGHT.iter().any(light) {
            return None;
        }
        let terms = self.terms(&p.request, Voice::User);
        terms.into_iter().find(|t| t.surface == verb)
    }
    /// The day on which something was written dates only an action that the
    /// text tells: "the breakdown was rated 3" is no breakdown, and "Ana sold
    /// me the tent" is no sale of mine.
    fn acted(&self, p: &Plan, id: usize, about: &str, action: &Term) -> bool {
        let terms = self.terms(about, Voice::User);
        if self.day(id, &terms, about).is_none_or(|d| d.2) {
            return true;
        }
        let (Some(r), Some(syntax)) = (self.reader, self.syntax) else {
            return true;
        };
        let own = |w: &str| {
            let w = w.trim_end_matches(['\'', '’']);
            matches!(w, "i" | "we" | "je" | "j" | "nous" | "on")
        };
        let mine = text::tokenize(&p.request).iter().any(|w| own(&w.lower));
        self.memory.turn(id).any(|i| {
            let s = &self.memory.statements[i];
            if s.intention {
                return false;
            }
            let french = text::french(&s.text);
            let read = Parsed::new(&s.text, french, syntax, &r.senses, &r.kinds);
            let facts = read.facts();
            facts.iter().any(|f| {
                if coming(&read.nodes, f.verb, french) {
                    return false;
                }
                let lemma = text::lemma(&read.nodes[f.verb].word.lower);
                let says = [lexicon::concept(&lemma), read.lemma[f.verb].as_str()];
                let same = says.iter().any(|w| self.memory.means(w, action));
                let agent = f.parts.iter().find(|p| p.0 == Role::Agent);
                let actor = agent.map(|a| own(&read.nodes[a.1].word.lower));
                same && !f.negative && (!mine || actor.unwrap_or(true))
            })
        })
    }
    fn when(&self, p: &Plan, about: &str) -> Option<Answer> {
        let anchors = self.anchors(about);
        let a = match self.action(p) {
            None => anchors.into_iter().next()?,
            Some(t) => {
                let told = |a: &Anchor| {
                    let mut turn = self.memory.turn(a.statement);
                    turn.any(|i| self.memory.supports(i, &t))
                        && (self.limits.certainty == 0. || self.acted(p, a.statement, about, &t))
                };
                let some = !anchors.is_empty();
                // The subject is known, the requested action is not.
                match anchors.into_iter().find(told) {
                    None if some => return self.refuse(),
                    a => a?,
                }
            }
        };
        let s = &self.memory.statements[a.statement];
        let moment = (s.day.filter(|_| self.limits.certainty > 0.))
            .and_then(|now| moment::told(&s.tokens, &s.text, now, a.day, p.french));
        if a.grain != Grain::Day && moment.is_none() {
            return None;
        }
        if self.contested(&a, about) {
            return self.refuse();
        }
        let text = moment.unwrap_or_else(|| self.date(a.statement, a.day, p.french));
        Some(Answer {
            text,
            evidence: vec![a.statement],
            operator: "date",
        })
    }
    /// "Where", "who" and "what" ask for a thing, a person or an action:
    /// "awesome", "Hey Sam" and "and I" are none.
    fn fitting(&self, p: &Plan, a: &Answer) -> bool {
        let (Some(r), Some(syntax), &[id]) = (self.reader, self.syntax, &a.evidence[..]) else {
            return true;
        };
        let s = &self.memory.statements[id].text;
        let Some(lo) = s.find(&a.text) else {
            return true;
        };
        let nodes = syntax.parse(s, text::french(s), &r.senses);
        let within = |n: &&Node| n.word.lo >= lo && n.word.hi <= lo + a.text.len();
        let own: Vec<&Node> = nodes.iter().filter(within).collect();
        let greets = |n: &&Node| {
            let hail = matches!(
                n.word.lower.as_str(),
                "hey"
                    | "hi"
                    | "hello"
                    | "wow"
                    | "aww"
                    | "yeah"
                    | "oh"
                    | "thanks"
                    | "congrats"
                    | "congratulations"
                    | "salut"
                    | "bonjour"
                    | "merci"
            );
            hail || n.tag() == "INTJ"
        };
        if own.first().is_some_and(greets) {
            return false;
        }
        // "How did it feel?" and "what colour is it?" ask for a quality.
        let quality = |t: &text::Token| {
            matches!(
                t.lower.as_str(),
                "how"
                    | "comment"
                    | "feel"
                    | "feeling"
                    | "ressentir"
                    | "describe"
                    | "color"
                    | "colour"
                    | "couleur"
            )
        };
        let speaks = |n: &&Node| {
            let w = n.word.lower.trim_end_matches(['\'', '’']);
            n.tag().starts_with("PRON")
                && matches!(w, "i" | "you" | "we" | "je" | "j" | "tu" | "vous" | "nous")
        };
        let names =
            |n: &&Node| matches!(n.tag(), "NOUN" | "PROPN" | "NUM") || n.tag().starts_with("VERB");
        text::tokenize(&p.request).iter().any(quality)
            || own.iter().any(names) && !own.iter().any(speaks)
    }
    /// Statements for the reader, best first, with their support. When the
    /// date is no word of the request, any number of statements may precede
    /// those of the period: the ones written in it are read past the bound.
    fn pool(&self, p: &Plan, terms: &[Term], hits: &[Hit], undated: bool) -> Vec<(usize, f32)> {
        const MOST: usize = 400;
        const POOL: usize = 12;
        let written = |h: &Hit| {
            let day = self.memory.statements[h.statement].day;
            let period = p.period.filter(|_| undated).zip(day);
            period.is_some_and(|(m, day)| overlaps(&m, day, Grain::Day))
        };
        let floor = if p.period.is_some() {
            self.limits.period
        } else {
            self.limits.rival
        };
        let top = hits.first().map_or(0., |h| h.score);
        if p.period.is_none() && top < self.limits.span {
            return vec![];
        }
        let mut pool = Vec::new();
        let mut timely = 0;
        let ranked = hits.iter().enumerate();
        for (_, h) in ranked.filter(|(i, h)| *i < MOST || written(h)) {
            // The next ones score less than a pool already full of the period.
            if h.score < floor || timely == POOL {
                break;
            }
            let time = p.period.is_some() && self.within(p, h.statement, terms);
            let score = h.score + if time { 0.25 } else { 0. };
            if (time || h.score >= top - 0.3) && self.grounded(terms, h) {
                pool.push((h.statement, score));
                timely += usize::from(time);
            }
        }
        pool.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        pool.truncate(POOL);
        pool
    }
    /// A complete, unambiguous coordinated subject is one span. Query
    /// the same index and enforce the same voice, period and evidence gates.
    /// No joining names across sentences or extending an arbitrary top span.
    fn coordinated(&self, p: &Plan, pool: &[(usize, f32)]) -> Option<Option<Answer>> {
        let q = text::tokenize(&p.request);
        let [who, verb] = q.as_slice() else {
            return None;
        };
        let french = match who.lower.as_str() {
            "qui" => true,
            "who" => false,
            _ => return None,
        };
        if verb.capital || text::stop(&verb.lower) || p.voice != Voice::User || p.period.is_some() {
            return None;
        }
        let plural = if french {
            plural_action(&verb.lower)?
        } else {
            verb.lemma.clone()
        };
        let alternate;
        let candidates = if french {
            // Singular and plural French verbs need not share an index key.
            let (terms, hits) = self.hits(&plural, p.voice);
            alternate = self.pool(p, &terms, &hits, false);
            if pool.iter().any(|a| !alternate.iter().any(|b| a.0 == b.0)) {
                return None;
            }
            &alternate[..]
        } else {
            pool
        };
        let &[(id, _)] = candidates else { return None };
        let s = &self.memory.statements[id];
        let [left, join, right, action] = s.tokens.as_slice() else {
            return None;
        };
        let name = |w: &text::Token| {
            w.capital && !text::stop(&w.lower) && w.lower.chars().all(char::is_alphabetic)
        };
        let matches = if french {
            action.lower == plural
        } else {
            text::lemma(&action.lower) == plural
        };
        if !matches
            || !name(left)
            || !name(right)
            || s.label != 0
            || s.question
            || s.intention
            || !s.user
            || !s
                .tokens
                .windows(2)
                .all(|pair| s.text[pair[0].hi..pair[1].lo].trim().is_empty())
        {
            return None;
        }
        match (french, join.lower.as_str()) {
            (true, "et") | (false, "and") => Some(Some(Answer {
                text: s.text[left.lo..right.hi].into(),
                evidence: vec![id],
                operator: "span",
            })),
            (true, "ou") | (false, "or") => Some(self.refuse()),
            _ => None,
        }
    }

    fn span(&self, p: &Plan, about: &str) -> Option<Answer> {
        let reader = self.reader?;
        let (mut terms, mut hits) = self.hits(about, p.voice);
        let lasting = self.limits.certainty > 0.;
        let undated = lasting && p.period.is_some() && self.undated(about, &mut terms);
        if undated {
            hits = self.found(&terms, p.voice);
        }
        if p.voice == Voice::Assistant {
            // The frame selects the conversation, the last clause the sentence.
            let clause = self.terms(&p.request, p.voice);
            let own = self.memory.search(&clause, p.voice);
            for h in &mut hits {
                let o = own
                    .iter()
                    .find(|o| o.statement == h.statement)
                    .map_or(0., |o| o.own);
                h.score = 0.5 * h.score + 0.5 * o;
            }
            hits.sort_by(|a, b| {
                b.score
                    .total_cmp(&a.score)
                    .then(a.statement.cmp(&b.statement))
            });
        }
        let mut pool = self.pool(p, &terms, &hits, undated);
        if let Some(answer) = self.coordinated(p, &pool) {
            return answer;
        }
        // A thing is where it was put last.
        let place = matches!(
            p.request.split(' ').next(),
            Some("Where" | "where" | "Où" | "où")
        );
        if place && p.version == Version::Latest {
            let named = || terms.iter().filter(|t| t.lemma != "now");
            let whole = |v: &(usize, f32)| named().all(|t| self.memory.supports(v.0, t));
            let day = |v: &(usize, f32)| (self.memory.statements[v.0].day, v.0);
            if let Some(last) = pool.iter().copied().filter(whole).max_by_key(day) {
                pool = vec![last];
            }
        }
        if let Some(find) = pattern(&p.request) {
            let top = pool.first()?.1;
            let read = pool
                .iter()
                .filter(|v| v.1 >= top * self.limits.revision)
                .filter_map(|v| {
                    let s = &self.memory.statements[v.0];
                    let (lo, hi) = find(&s.tokens)?;
                    Some((
                        s.day,
                        v.0,
                        s.text[s.tokens[lo].lo..s.tokens[hi - 1].hi].to_owned(),
                    ))
                });
            let best = match p.version {
                Version::Latest => read.max(),
                Version::Earliest => read.min(),
            };
            if let Some((_, id, text)) = best {
                return Some(Answer {
                    text,
                    evidence: vec![id],
                    operator: "habit",
                });
            }
        }
        let weight = self.limits.weight;
        let found = reader.extract(
            self.memory,
            &p.request,
            &pool,
            p.version == Version::Latest,
            weight,
            self.limits.certainty,
        );
        found.filter(|a| self.limits.certainty == 0. || self.fitting(p, a))
    }
}
/// Third-person present agreement for short questions. Keep this local:
/// globally stripping -ent would also change nouns and learned features.
fn plural_action(verb: &str) -> Option<String> {
    let irregular = match verb {
        "va" => "vont",
        "lit" => "lisent",
        "écrit" => "écrivent",
        "court" => "courent",
        "vient" => "viennent",
        "voit" => "voient",
        "rit" => "rient",
        "prend" => "prennent",
        "boit" => "boivent",
        _ if verb.ends_with("dort") => return Some(format!("{}ment", verb.strip_suffix('t')?)),
        _ if verb.ends_with('e') => return Some(format!("{verb}nt")),
        _ if verb.ends_with("it") => return Some(format!("{}ssent", verb.strip_suffix('t')?)),
        _ if verb.ends_with("rt") => return Some(format!("{verb}ent")),
        _ => return None,
    };
    Some(irregular.into())
}

/// The clause announces an action: "I will sell", "je vendrai".
fn promise(t: &[text::Token]) -> bool {
    t.iter().any(|w| modal(&w.lower) || future(&w.lower))
}
fn modal(w: &str) -> bool {
    matches!(w, "will" | "ll" | "would" | "shall")
}
/// Endings of the French future, also those of nouns such as "caméra".
fn future(w: &str) -> bool {
    let end = ["rai", "ras", "ra", "rons", "rez", "ront"];
    w.len() > 4 && end.iter().any(|e| w.ends_with(e))
}
/// This verb, not another word of its sentence, tells an action to come: "I
/// will sell", "je vendrai". "I will sell it and buy a bike" shares its "will".
fn coming(nodes: &[Node], verb: usize, french: bool) -> bool {
    let mut v = verb;
    for _ in 0..nodes.len() {
        let n = &nodes[v];
        if french && future(&n.word.lower) {
            return true;
        }
        if nodes.iter().any(|m| m.head == v && modal(&m.word.lower)) {
            return true;
        }
        let bare = text::lemma(&n.word.lower) == n.word.lower;
        if french || !bare || n.label() != "conj" || n.head >= nodes.len() {
            return false;
        }
        v = n.head;
    }
    false
}
type Find = fn(&[text::Token]) -> Option<(usize, usize)>;
/// "How often" is answered by an expression of fixed form.
fn pattern(request: &str) -> Option<Find> {
    let q = request.trim_start().to_lowercase();
    let any = |l: &[&str]| l.iter().any(|w| q.contains(w));
    if any(&["how often", "how frequently", "quelle fréquence"]) {
        Some(frequency)
    } else {
        None
    }
}
fn frequency(t: &[text::Token]) -> Option<(usize, usize)> {
    let w = |i: usize| t.get(i).map_or("", |t| t.lower.as_str());
    let period = |i: usize| {
        matches!(
            w(i),
            "day"
                | "days"
                | "week"
                | "weeks"
                | "month"
                | "months"
                | "year"
                | "years"
                | "morning"
                | "evening"
                | "night"
                | "weekend"
                | "weekday"
                | "jour"
                | "jours"
                | "semaine"
                | "semaines"
                | "mois"
                | "an"
                | "ans"
                | "matin"
                | "soir"
                | "weekends"
        ) || calendar::week_day(w(i)).is_some()
    };
    let times = |i: usize| matches!(w(i), "times" | "fois" | "time");
    (0..t.len()).find_map(|i| match w(i) {
        "every" | "each" | "chaque" => (i + 1..i + 3).find(|&k| period(k)).map(|k| (i, k + 1)),
        "tous" | "toutes" if w(i + 1) == "les" => {
            (i + 2..i + 4).find(|&k| period(k)).map(|k| (i, k + 1))
        }
        "daily" | "weekly" | "monthly" => Some((i, i + 1)),
        "once" | "twice" | "thrice"
            if matches!(w(i + 1), "a" | "per" | "every" | "each") && period(i + 2) =>
        {
            Some((i, i + 3))
        }
        _ if times(i)
            && i > 0
            && matches!(w(i + 1), "a" | "per" | "par" | "every" | "each" | "chaque")
            && period(i + 2) =>
        {
            Some((i - 1, i + 3))
        }
        _ => None,
    })
}
/// Length of a duration in days.
fn length(q: &Quantity) -> Option<i32> {
    let n = i128::from(q.hundredths);
    let days = match q.unit {
        Unit::Day => n / 100,
        Unit::Week => n * 7 / 100,
        Unit::Month => n * 3044 / 10_000,
        Unit::Year => n * 36_525 / 10_000,
        _ => return None,
    };
    // A longer interval cannot fit between two accepted calendar dates.
    let max = calendar::days(2199, 12, 31) - calendar::days(1900, 1, 1);
    i32::try_from(days).ok().filter(|v| (0..=max).contains(v))
}
fn spoken(q: &Quantity, fr: bool) -> String {
    let m = q.hundredths / 100;
    if q.unit == Unit::Month && q.compound && m >= 12 {
        let years = quantity::render(m / 12 * 100, Unit::Year, fr);
        if m % 12 == 0 {
            return years;
        }
        let word = if fr { "et" } else { "and" };
        return format!(
            "{years} {word} {}",
            quantity::render(m % 12 * 100, Unit::Month, fr)
        );
    }
    quantity::render(q.hundredths, q.unit, fr)
}
/// First day after the period named by the question.
fn period_end(m: &calendar::Mention) -> i32 {
    match m.grain {
        Grain::Day => m.day + 1,
        Grain::Week => m.day + 7,
        Grain::Month => match calendar::civil(m.day) {
            (y, 12, _) => calendar::days(y + 1, 1, 1),
            (y, month, _) => calendar::days(y, month + 1, 1),
        },
        Grain::Year => calendar::days(calendar::civil(m.day).0 + 1, 1, 1),
    }
}
/// Does an observation on `day` fall in the period named by the question?
fn overlaps(m: &calendar::Mention, day: i32, grain: Grain) -> bool {
    let (extent, before) = match m.grain {
        Grain::Day => (0, 0),
        Grain::Week => (4, 4),
        Grain::Month => (31, 0),
        Grain::Year => (366, 0),
    };
    let doubt = match grain {
        Grain::Day => 1,
        Grain::Week => 4,
        Grain::Month => 8,
        Grain::Year => 90,
    };
    (m.day - before - doubt..=m.day + extent + doubt).contains(&day)
}
fn suffix(d: u32) -> &'static str {
    match d {
        1 | 21 | 31 => "st",
        2 | 22 => "nd",
        3 | 23 => "rd",
        _ => "th",
    }
}
fn strip_article(s: &str) -> String {
    let t = text::tokenize(s);
    match t.first() {
        Some(a)
            if matches!(a.lower.as_str(), "the" | "le" | "la" | "les" | "a" | "an")
                && t.len() > 1 =>
        {
            s[t[1].lo..].to_owned()
        }
        _ => s.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::episodic::plan;
    /// Head and label of each word.
    fn tree(words: &[(&str, usize, &str)]) -> Vec<Node> {
        use crate::episodic::syntax::{Word, LABELS};
        let node = |&(w, head, label): &(&str, usize, &str)| Node {
            word: Word {
                lo: 0,
                hi: 0,
                lower: w.into(),
            },
            tag: 0,
            head,
            label: LABELS.iter().position(|l| *l == label).unwrap() as u8,
        };
        words.iter().map(node).collect()
    }
    #[test]
    fn only_the_verb_that_tells_the_action_can_put_it_in_the_future() {
        let camera = [("i", 1, "nsubj"), ("sold", 1, "root"), ("camera", 1, "obj")];
        assert!(!coming(&tree(&camera), 1, false));
        let vendu = [
            ("j", 1, "nsubj"),
            ("vendu", 1, "root"),
            ("caméra", 1, "obj"),
        ];
        assert!(!coming(&tree(&vendu), 1, true));
        let vendrai = [
            ("je", 1, "nsubj"),
            ("vendrai", 1, "root"),
            ("tente", 1, "obj"),
        ];
        assert!(coming(&tree(&vendrai), 1, true));
        // "I will sell it and buy a bike" plans both, "I sold it and will buy
        // a bike" only the second.
        let both = [
            ("will", 1, "aux"),
            ("sell", 1, "root"),
            ("it", 1, "obj"),
            ("buy", 1, "conj"),
        ];
        assert!(coming(&tree(&both), 1, false) && coming(&tree(&both), 3, false));
        let second = [
            ("sold", 0, "root"),
            ("it", 0, "obj"),
            ("will", 3, "aux"),
            ("buy", 0, "conj"),
        ];
        assert!(!coming(&tree(&second), 0, false) && coming(&tree(&second), 3, false));
    }
    /// Answer without citations, `None` for silence and `-` for a refusal.
    fn ask(rows: &[&str], q: &str) -> Option<String> {
        let mut m = Memory::default();
        for (i, r) in rows.iter().enumerate() {
            m.append(i as u64, r);
        }
        let r = Reasoner {
            memory: &m,
            now: calendar::valid(2026, 6, 1),
            limits: Limits::default(),
            reader: None,
            syntax: None,
            refused: Cell::new(false),
        };
        let a = r.run(&plan::plan(q, r.now, None)).map(|a| a.text);
        a.or_else(|| r.refused.get().then(|| "-".into()))
    }
    fn is(rows: &[&str], q: &str, a: &str) {
        assert_eq!(ask(rows, q).as_deref(), Some(a), "{q}");
    }
    #[test]
    fn the_period_of_a_question_outweighs_many_older_notes() {
        let mut m = Memory::default();
        for i in 0..450 {
            m.append(i, "2022-03-10 I adopted a small pet.");
        }
        m.append(450, "2022-04-12 I adopted a tortoise.");
        let r = Reasoner {
            memory: &m,
            now: None,
            limits: Limits::lasting(),
            reader: None,
            syntax: None,
            refused: Cell::new(false),
        };
        let q = "What did I adopt in April 2022?";
        let mut p = plan::plan(q, None, None);
        p.period = plan::dated(q);
        let mut terms = r.terms(q, Voice::User);
        assert!(r.undated(q, &mut terms));
        let hits = r.found(&terms, Voice::User);
        assert_eq!(r.pool(&p, &terms, &hits, true)[0].0, 450);
    }
    #[test]
    fn a_delay_joins_two_sessions_about_one_object() {
        let sent = "2026/04/02 (Thu) 08:00 user I sent my file for the crane on April 1, 2026.";
        let got = "2026/04/09 (Thu) 08:00 user I received my file for the crane on April 7, 2026.";
        let other = "2026/04/09 (Thu) 08:00 user I received my file for the pump on April 5, 2026.";
        let q = "How many days after I sent my file for the crane did I receive my file?";
        is(&[sent, other, got], q, "6 days");
        // Another object, another order or two rival dates decide nothing.
        is(&[sent, other], q, "-");
        is(
            &[
                sent,
                "2026/04/09 (Thu) 08:00 user I received my file for the crane on March 30, 2026.",
            ],
            q,
            "-",
        );
        is(
            &[
                sent,
                got,
                "2026/04/09 (Thu) 08:00 user I received my file for the crane on April 8, 2026.",
            ],
            q,
            "-",
        );
    }
    #[test]
    fn a_count_can_be_revised_withdrawn_or_contested() {
        let q = "How many crates do I currently have for the depot?";
        let old = "2026/04/02 (Thu) 08:00 user I currently have 10 crates for the depot.";
        let new = "2026/04/05 (Sun) 08:00 user Update: I now have 4 crates for the depot.";
        let lost =
            "2026/04/08 (Wed) 08:00 user I lost track of the number of crates for the depot.";
        is(&[old, new], q, "4");
        is(&[new, old], q, "4");
        is(&[old, new, lost], q, "-");
        is(&[lost, old], q, "-");
        is(
            &[
                old,
                "2026/04/02 (Thu) 08:00 user I currently have 7 crates for the depot.",
            ],
            q,
            "-",
        );
        is(
            &[
                lost,
                "2026/04/09 (Thu) 08:00 user I currently have 3 crates for the depot.",
            ],
            q,
            "3",
        );
    }
    #[test]
    fn a_count_of_a_past_period_ignores_later_ones() {
        let may = "2026/05/10 (Sun) 08:00 user I have 20 coins.";
        let june = "2026/06/01 (Mon) 08:00 user I have 40 coins.";
        let q = "How many coins did I have last month?";
        is(&[may, june], q, "20");
        is(&[may, june], "How many coins do I have?", "40");
        assert_eq!(ask(&[june], q), None);
    }
    #[test]
    fn an_addition_is_cited_with_the_count_that_it_changes() {
        let mut m = Memory::default();
        m.append(1, "2026/05/02 (Sat) 08:00 user I have 20 coins.");
        m.append(2, "2026/05/10 (Sun) 08:00 user I just added a new coin.");
        m.append(3, "2026/05/20 (Wed) 08:00 user I just added another coin.");
        let r = Reasoner {
            memory: &m,
            now: calendar::valid(2026, 6, 1),
            limits: Limits::default(),
            reader: None,
            syntax: None,
            refused: Cell::new(false),
        };
        let plan = plan::plan("How many coins do I have?", r.now, None);
        let a = r.run(&plan).unwrap();
        assert_eq!((a.text.as_str(), a.evidence), ("22", vec![0, 1, 2]));
    }
    #[test]
    fn a_corrected_date_replaces_the_first_one() {
        let a = "2026/04/02 (Thu) 08:00 user I ordered the gearbox on March 28, 2026.";
        let b = "2026/04/03 (Fri) 08:00 user Correction: I ordered the gearbox on March 30, 2026 and not on March 28.";
        is(&[a], "When did I order the gearbox?", "2026-03-28");
        is(&[a, b], "When did I order the gearbox?", "2026-03-30");
        let c = "2026/04/02 (Thu) 08:00 user I sent the gearbox on March 28, 2026.";
        let d = "2026/04/03 (Fri) 08:00 user I washed the car.";
        let e = "2026/04/04 (Sat) 08:00 user We painted the office.";
        is(&[c, d, e], "When did I receive the gearbox?", "-");
        // A correction of another machine says nothing of this one.
        let f = "2026/04/09 (Thu) 08:00 user I was wrong about the crane. The right date is April 1, 2026.";
        is(&[c, d, e, f], "When did I send the gearbox?", "2026-03-28");
    }
    #[test]
    fn a_quotation_is_dated_by_its_turn() {
        let a = "2026/04/02 (Thu) 08:00 user On March 3, 2026 I checked the blue valve.";
        let b = "2026/04/06 (Mon) 08:00 user The blue valve works.";
        is(
            &[a, b],
            "When did I last mention “blue valve”?",
            "2026-04-06",
        );
        is(
            &[a, b],
            "When did I first write “blue valve”?",
            "2026-04-02",
        );
        is(&[a, b], "When did I say “blue valve”?", "-");
    }
    #[test]
    fn the_habit_of_somebody_else_is_no_answer() {
        let q = "How often do I visit the depot?";
        let son = "2026/04/02 (Thu) 08:00 user My son visits the depot every month.";
        let me = "2026/04/02 (Thu) 08:00 user I visit the depot twice a week.";
        assert_ne!(ask(&[son], q).as_deref(), Some("every month"));
        assert_ne!(ask(&[me], q).as_deref(), Some("-"));
    }
    #[test]
    fn plan_do_check_act_and_failure_modes() {
        let rows = [
            "2026/04/02 (Thu) 08:00 user The severity of the seal leak is 8.",
            "2026/04/03 (Fri) 08:00 user The occurrence of the seal leak is 3.",
            "2026/04/04 (Sat) 08:00 user The detection of the seal leak is 5.",
        ];
        let q = "What is the criticality of the seal leak?";
        is(&rows, q, "120");
        is(&rows[..2], q, "-");
        let rows = [
            "2026/04/02 (Thu) 08:00 user The press had 14 defects.",
            "2026/05/02 (Sat) 08:00 user The press had 5 defects.",
        ];
        is(
            &rows,
            "By how many did the number of defects of the press drop?",
            "9",
        );
    }
}
