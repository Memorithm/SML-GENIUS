//! Statement-grained episodic memory. One statement is one sentence of one
//! recorded turn, with its session, author and day. The byte budget of an
//! answer therefore pays for the sentences used as evidence instead of whole
//! 512-character passages, so several sessions fit under the same ceiling.
use super::{
    calendar::{self, Mention},
    kinds::Kinds,
    lexicon,
    quantity::{self, Quantity},
    text::{self, Token},
};
use std::collections::BTreeMap;

pub struct Statement {
    pub session: u64,
    pub turn: u32,
    pub user: bool,
    /// Day on which the turn was recorded, when the journal gives one.
    pub day: Option<i32>,
    pub text: String,
    pub tokens: Vec<Token>,
    /// Interned content concepts, sorted.
    concepts: Vec<u32>,
    /// Tokens of the name that opens the turn: two in "Jean Petit: Bonjour".
    pub label: usize,
    pub question: bool,
    /// Wish, plan or hypothesis. It is not an observed event.
    pub intention: bool,
}
impl Statement {
    pub fn quantities(&self) -> Vec<Quantity> {
        quantity::quantities(&self.tokens, &self.text)
    }
    pub fn mentions(&self) -> Vec<Mention> {
        self.day
            .map(|d| calendar::mentions(&self.tokens, &self.text, d))
            .unwrap_or_default()
    }
}

#[derive(Default)]
pub struct Memory<'a> {
    pub(super) analysis: Option<&'a super::nir_analysis::Analysis<'a>>,
    generation: u64,
    /// Learned link between the words of two languages.
    kinds: Option<&'a Kinds>,
    pub statements: Vec<Statement>,
    names: BTreeMap<String, u32>,
    postings: Vec<Vec<u32>>,
    /// Concepts of one action: `calibration` and `calibrate`.
    kin: Vec<Vec<u32>>,
    /// Action nouns of the memory, by the verbs that they may come from.
    actions: BTreeMap<String, Vec<u32>>,
    /// First statement of every turn and of every session.
    turns: Vec<(usize, usize)>,
    sessions: BTreeMap<u64, Vec<usize>>,
    users: usize,
    /// A turn may open with the name of its author.
    pub named: bool,
}
/// Bytes of the name that opens a turn: "Ana: ", "Jean Petit : ".
fn label(body: &str) -> Option<usize> {
    let (name, rest) = body.split_once(':')?;
    let proper = |w: &str| {
        w.starts_with(char::is_uppercase) && w.chars().all(|c| c.is_alphabetic() || c == '-')
    };
    let words = || name.trim_end().split(' ');
    (words().count() <= 2 && words().all(proper) && rest.starts_with(' ')).then_some(name.len())
}

/// One requested term with its rarity among the user's statements.
#[derive(Clone, Debug)]
pub struct Term {
    pub concept: Option<u32>,
    /// Other words of the memory for the same action.
    pub kin: Vec<u32>,
    pub weight: f32,
    pub name: bool,
    pub lemma: String,
    pub surface: String,
    /// Statements that contain the term, and all statements of that voice.
    pub seen: f32,
    pub total: f32,
}
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub statement: usize,
    /// Weighted fraction of the request supported by the statement, its turn
    /// and its session, in [0, 1].
    pub score: f32,
    /// Fraction supported by the statement alone.
    pub own: f32,
    /// Fraction supported by the complete turn.
    pub turn: f32,
}

/// Who is expected to have asserted the requested content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Voice {
    User,
    Assistant,
}

fn intention(t: &[Token]) -> bool {
    let w = |i: usize| t.get(i).map_or("", |v| v.lower.as_str());
    (0..t.len()).any(|i| {
        matches!(
            w(i),
            "planning"
                | "considering"
                | "hoping"
                | "wish"
                | "maybe"
                | "might"
                | "envisage"
                | "aimerais"
                | "voudrais"
                | "souhaite"
        ) || matches!(
            (w(i), w(i + 1)),
            ("thinking", "of" | "about")
                | ("want" | "need" | "like" | "going" | "plan", "to")
                | ("looking", "to" | "for")
                | ("should", "i")
                | ("i", "ll")
                | ("pense", "à")
        )
    })
}

/// Verbs that an action noun may come from: `replacement`, `replace`. The
/// stem must be long enough, so that a station does not state.
fn verbs(word: &str, least: usize) -> Vec<String> {
    let ends = [
        "issage", "age", "issement", "ement", "ment", "isation", "ation", "ition", "tion", "ion",
        "aison", "ure",
    ];
    // A lemma has lost its last vowel: `nettoyag`, `mesur`.
    let whole = match word.ends_with("ag") || word.ends_with("ur") {
        true => format!("{word}e"),
        false => word.to_owned(),
    };
    let word = whole.as_str();
    if matches!(word, "department" | "apartment" | "appartement") {
        return vec![];
    }
    ends.iter()
        .filter_map(|e| word.strip_suffix(e))
        .filter(|s| {
            let n = s.chars().count();
            n >= least || word.ends_with("age") && n + 1 >= least
        })
        .flat_map(|s| {
            [
                s.to_owned(),
                format!("{s}e"),
                format!("{s}er"),
                format!("{s}é"),
            ]
        })
        .map(|w| lexicon::concept(&text::lemma(&w)).to_owned())
        .collect()
}

impl<'a> Memory<'a> {
    pub fn new(kinds: Option<&'a Kinds>) -> Self {
        Self {
            kinds,
            ..Self::default()
        }
    }
    /// Tokens whose lemma is shared by both languages, and the concept that
    /// each word had in its own language.
    fn read(&self, s: &str) -> (Vec<Token>, Vec<String>) {
        let mut tokens = text::tokenize(s);
        let french = text::french_tokens(s, &tokens);
        lexicon::phrasal(&mut tokens);
        let concepts = |t: &[Token]| -> Vec<String> {
            let own = t.iter().map(|t| lexicon::concept(&t.lemma).to_owned());
            own.collect()
        };
        if french {
            // The oven is spelled like an English number, the summer like a
            // participle.
            for i in 0..tokens.len() {
                let before = i.checked_sub(1).map_or("", |k| tokens[k].lower.as_str());
                let word = match tokens[i].lower.as_str() {
                    "four" => "fourneau",
                    "été" if matches!(before, "l" | "d" | "cet" | "en" | "chaque") => "summer",
                    _ => continue,
                };
                (tokens[i].lower, tokens[i].lemma) = (word.into(), word.into());
            }
            let own = concepts(&tokens);
            if let Some(k) = self.kinds {
                k.bridge(&mut tokens);
            }
            return (tokens, own);
        }
        let own = concepts(&tokens);
        (tokens, own)
    }
    pub fn is_empty(&self) -> bool {
        self.statements.is_empty()
    }
    fn intern(&mut self, s: &str) -> u32 {
        if let Some(&i) = self.names.get(s) {
            return i;
        }
        let i = self.postings.len() as u32;
        self.names.insert(s.to_owned(), i);
        self.postings.push(Vec::new());
        self.kin
            .push(self.actions.get(s).cloned().unwrap_or_default());
        for n in self.kin[i as usize].clone() {
            self.kin[n as usize].push(i);
        }
        for v in verbs(s, 5) {
            if let Some(&k) = self.names.get(&v).filter(|k| **k != i) {
                self.kin[k as usize].push(i);
                self.kin[i as usize].push(k);
            }
            self.actions.entry(v).or_default().push(i);
        }
        i
    }
    /// A journal turn. The optional `date role` prefix is the A9 replay
    /// convention; it gives a day and an author, never an authorization.
    pub fn append(&mut self, session: u64, raw: &str) {
        let profile = self.analysis.filter(|a| a.profiling());
        if profile.is_some() {
            self.generation = super::nir_analysis::hint((self.generation, session, raw));
        }
        let day = calendar::header(raw);
        let (mut user, mut body) = (true, raw);
        if day.is_some() {
            let mut rest = raw[10..].trim_start();
            for _ in 0..2 {
                // Weekday and clock are optional.
                if let Some((a, b)) = rest.split_once(' ') {
                    // "John: Hello" opens with a name of the same length.
                    let hour = !self.named || a.starts_with(|c: char| c.is_ascii_digit());
                    if a.starts_with('(') || (a.contains(':') && a.len() == 5 && hour) {
                        rest = b;
                    }
                }
            }
            if let Some(b) = rest.strip_prefix("user ") {
                rest = b;
            } else if let Some(b) = rest.strip_prefix("assistant ") {
                (user, rest) = (false, b);
            }
            body = rest;
        }
        let first = self.statements.len();
        let turn = self.turns.len() as u32;
        let opening = label(body).filter(|_| self.named).unwrap_or(0);
        for (a, b) in text::sentences(body) {
            let s = &body[a..b];
            let start = profile.map(|_| std::time::Instant::now());
            let (tokens, own) = self.read(s);
            if let Some((a, t)) = profile.zip(start) {
                let bytes = tokens
                    .iter()
                    .map(|w| size_of::<Token>() + w.lower.len() + w.lemma.len())
                    .sum::<usize>()
                    + own
                        .iter()
                        .map(|w| size_of::<String>() + w.len())
                        .sum::<usize>();
                a.record("tokens", t, bytes, || super::nir_analysis::hint(s));
            }
            let mut concepts: Vec<u32> = (tokens.iter().zip(&own))
                .filter(|t| !text::stop(&t.0.lower))
                .flat_map(|(t, own)| [lexicon::concept(&t.lemma), own])
                .map(|c| self.intern(c))
                .collect();
            concepts.sort_unstable();
            concepts.dedup();
            let label = tokens.iter().take_while(|t| a + t.hi <= opening).count();
            let id = self.statements.len() as u32;
            for &c in &concepts {
                self.postings[c as usize].push(id);
            }
            self.sessions.entry(session).or_default().push(id as usize);
            self.users += usize::from(user);
            self.statements.push(Statement {
                session,
                turn,
                user,
                day,
                text: s.to_owned(),
                intention: intention(&tokens),
                tokens,
                concepts,
                label,
                question: s.ends_with('?'),
            });
        }
        self.turns.push((first, self.statements.len()));
    }
    pub(super) fn turn_starts(&self) -> impl Iterator<Item = usize> + '_ {
        self.turns.iter().filter_map(|&(a, b)| (a < b).then_some(a))
    }
    pub fn turn(&self, id: usize) -> std::ops::Range<usize> {
        let (a, b) = self.turns[self.statements[id].turn as usize];
        a..b
    }
    pub fn session(&self, id: usize) -> &[usize] {
        &self.sessions[&self.statements[id].session]
    }
    /// Distinct content terms of a request. A term unknown to the memory
    /// keeps its full weight, so that an absent entity lowers every score.
    /// Verb of an action noun that no statement uses: `montage` for `monté`,
    /// `replacement` for `replaced`. Only a verb of the memory is accepted.
    fn action(&self, word: &str) -> Option<String> {
        let verb = verbs(word, 4)
            .into_iter()
            .find(|w| self.names.contains_key(w));
        verb.or_else(|| {
            let noun = *self
                .actions
                .get(lexicon::concept(&text::lemma(word)))?
                .first()?;
            let name = self.names.iter().find(|n| *n.1 == noun);
            name.map(|n| n.0.clone())
        })
    }
    pub fn terms(&self, request: &str, voice: Voice) -> Vec<Term> {
        let mut out: Vec<Term> = Vec::new();
        let (tokens, own) = self.read(request);
        for (i, (t, own)) in tokens.iter().zip(&own).enumerate() {
            if text::stop(&t.lower)
                || lexicon::empty(&t.lemma)
                || lexicon::empty(own)
                || (!t.capital && quantity::word(&t.lower))
            {
                continue;
            }
            let mut key = lexicon::concept(&t.lemma);
            let verb = if self.names.contains_key(key) {
                None
            } else {
                self.action(&t.lower)
            };
            if let Some(v) = &verb {
                key = v;
            }
            if out.iter().any(|v| v.lemma == key) {
                continue;
            }
            let concept = self.names.get(key).copied();
            let mut kin: Vec<u32> = (concept.into_iter())
                .chain(self.names.get(own).copied())
                .flat_map(|c| std::iter::once(c).chain(self.kin[c as usize].iter().copied()))
                .filter(|c| Some(*c) != concept)
                .collect();
            kin.sort_unstable();
            kin.dedup();
            let mut uses: Vec<u32> = (concept.iter().chain(&kin))
                .flat_map(|&c| self.postings[c as usize].iter().copied())
                .filter(|&s| self.statements[s as usize].user == (voice == Voice::User))
                .collect();
            uses.sort_unstable();
            uses.dedup();
            let seen = uses.len();
            let n = match voice {
                Voice::User => self.users,
                Voice::Assistant => self.statements.len() - self.users,
            };
            out.push(Term {
                concept,
                kin,
                weight: ((n as f32 + 1.) / (seen as f32 + 0.5)).ln().max(0.1),
                name: t.capital && i > 0 && calendar::month(&t.lower).is_none(),
                lemma: key.to_owned(),
                surface: t.lower.clone(),
                seen: seen as f32,
                total: n as f32,
            });
        }
        out
    }
    fn covers(&self, ids: impl Iterator<Item = usize>, terms: &[Term]) -> f32 {
        let mut left: Vec<&Term> = terms.iter().collect();
        for id in ids {
            left.retain(|t| !self.supports(id, t));
            if left.is_empty() {
                break;
            }
        }
        let all: f32 = terms.iter().map(|t| t.weight).sum();
        1. - left.iter().map(|t| t.weight).sum::<f32>() / all.max(1e-6)
    }
    pub fn supports(&self, id: usize, t: &Term) -> bool {
        let c = &self.statements[id].concepts;
        let mut words = t.concept.iter().chain(&t.kin);
        words.any(|k| c.binary_search(k).is_ok())
    }
    /// The word names the requested term, by itself or by its family.
    pub fn means(&self, concept: &str, t: &Term) -> bool {
        t.lemma == concept
            || self
                .names
                .get(concept)
                .is_some_and(|k| t.concept == Some(*k) || t.kin.contains(k))
    }
    /// Accept one more word of the memory for a requested term.
    pub fn widen(&self, t: &mut Term, concept: &str) {
        if let Some(&k) = self.names.get(concept) {
            if t.concept != Some(k) && !t.kin.contains(&k) {
                t.kin.push(k);
            }
        }
    }
    /// Concepts of a statement, dates and stop words aside.
    pub fn subject(&self, id: usize) -> Vec<u32> {
        let s = &self.statements[id];
        let dates = s.mentions();
        let free = |i: &usize| !dates.iter().any(|m| (m.lo..m.hi).contains(i));
        let words = (0..s.tokens.len()).filter(free).map(|i| &s.tokens[i]);
        words
            .filter(|t| !text::stop(&t.lower))
            .filter_map(|t| self.names.get(lexicon::concept(&t.lemma)).copied())
            .collect()
    }
    /// Statements that use a concept.
    pub fn with(&self, concept: u32) -> impl Iterator<Item = usize> + '_ {
        self.postings[concept as usize].iter().map(|&v| v as usize)
    }
    /// The statement uses this concept.
    pub fn says(&self, id: usize, concept: &str) -> bool {
        self.names
            .get(concept)
            .is_some_and(|k| self.statements[id].concepts.binary_search(k).is_ok())
    }
    /// Ranked statements for a request. Session context can only confirm a
    /// statement that already shares a term with the request.
    pub fn search(&self, terms: &[Term], voice: Voice) -> Vec<Hit> {
        let Some(a) = self.analysis.filter(|a| a.profiling()) else {
            return self.ranked(terms, voice);
        };
        let t = std::time::Instant::now();
        let hits = self.ranked(terms, voice);
        a.record("retrieval", t, hits.len() * size_of::<Hit>(), || {
            let mut k = super::nir_analysis::hint((self.generation, voice == Voice::User));
            for term in terms {
                k = super::nir_analysis::hint((
                    k,
                    term.concept,
                    &term.kin,
                    term.weight.to_bits(),
                    term.name,
                    &term.lemma,
                    &term.surface,
                    term.seen.to_bits(),
                    term.total.to_bits(),
                ));
            }
            k
        });
        hits
    }

    /// "How often do you go to the park?", then "A few times a week.": the
    /// answer shares no word with the request, the question before it does.
    /// The first statements of the next turn get this share of its support.
    pub fn replies(&self, terms: &[Term], voice: Voice, hits: &mut Vec<Hit>) {
        const SHARE: f32 = 0.9;
        const LENGTH: usize = 3;
        let mut turns: Vec<u32> = (terms.iter())
            .flat_map(|t| t.concept.iter().chain(&t.kin))
            .flat_map(|&c| &self.postings[c as usize])
            .map(|&i| &self.statements[i as usize])
            .filter(|s| s.question)
            .map(|s| s.turn)
            .collect();
        turns.sort_unstable();
        turns.dedup();
        let mut found: BTreeMap<usize, f32> = BTreeMap::new();
        for turn in turns.into_iter().map(|t| t as usize) {
            let (a, b) = self.turns[turn];
            let Some(&(lo, hi)) = self.turns.get(turn + 1).filter(|t| t.0 < t.1) else {
                continue;
            };
            let next = &self.statements[lo];
            if next.session != self.statements[a].session || next.user != (voice == Voice::User) {
                continue;
            }
            let score = SHARE * self.covers(a..b, terms);
            let told = (lo..hi.min(lo + LENGTH)).filter(|&i| !self.statements[i].question);
            found.extend(told.map(|i| (i, score)));
        }
        for h in hits.iter_mut() {
            if let Some(score) = found.remove(&h.statement) {
                h.score = h.score.max(score);
            }
        }
        hits.extend(found.into_iter().map(|(statement, score)| Hit {
            statement,
            score,
            own: 0.,
            turn: 0.,
        }));
        rank(hits);
    }
    fn ranked(&self, terms: &[Term], voice: Voice) -> Vec<Hit> {
        if terms.is_empty() {
            return Vec::new();
        }
        let wanted = voice == Voice::User;
        // Bound storage by the number of statements, even with repeated
        // terms. Traversal keeps the original sorted, unique tie order.
        let mut marked = vec![false; self.statements.len()];
        for t in terms {
            for &c in t.concept.iter().chain(&t.kin) {
                for &i in &self.postings[c as usize] {
                    marked[i as usize] = true;
                }
            }
        }
        let seen = marked
            .into_iter()
            .enumerate()
            .filter_map(|(i, hit)| hit.then_some(i));
        let mut turns: BTreeMap<u32, f32> = BTreeMap::new();
        let mut sessions: BTreeMap<u64, f32> = BTreeMap::new();
        let mut out = Vec::new();
        for id in seen {
            let s = &self.statements[id];
            if s.user != wanted {
                continue;
            }
            let own = self.covers(std::iter::once(id), terms);
            let turn = *turns
                .entry(s.turn)
                .or_insert_with(|| self.covers(self.turn(id), terms));
            let session = *sessions.entry(s.session).or_insert_with(|| {
                let same = self.session(id).iter().copied();
                self.covers(same.filter(|&i| self.statements[i].user == wanted), terms)
            });
            let mut score = own + 0.5 * (turn - own) + 0.25 * (session - turn);
            if s.question {
                score *= 0.85;
            }
            if s.intention {
                score *= 0.85;
            }
            // Pasted tables and documents contain every word.
            if s.tokens.len() > 60 {
                score *= 60. / s.tokens.len() as f32;
            }
            out.push(Hit {
                statement: id,
                score,
                own,
                turn,
            });
        }
        rank(&mut out);
        out
    }
}
fn rank(hits: &mut [Hit]) {
    hits.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then(a.statement.cmp(&b.statement))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_reply_is_found_by_the_question_before_it() {
        let mut m = Memory::default();
        m.append(1, "2026-04-02 Ana: How often do you go to the park?");
        m.append(1, "2026-04-02 Leo: We go a few times a week.");
        m.append(2, "2026-04-03 Leo: Dinner was late.");
        let terms = m.terms("How often does Leo visit the park?", Voice::User);
        let place = |hits: &[Hit]| hits.iter().position(|h| h.statement == 1);
        let mut hits = m.search(&terms, Voice::User);
        let before = hits.iter().find(|h| h.statement == 1).map(|h| h.score);
        m.replies(&terms, Voice::User, &mut hits);
        let after = hits.iter().find(|h| h.statement == 1).map(|h| h.score);
        assert!(after > before && place(&hits) < Some(2));
        // The next session replies to nothing.
        assert!(hits.iter().all(|h| h.statement != 2 || h.score < 0.5));
    }
    #[test]
    fn a_turn_keeps_the_name_of_its_author() {
        let mut m = Memory {
            named: true,
            ..Memory::default()
        };
        m.append(1, "2026-04-02 John: Good news. I sold the crane.");
        m.append(1, "2026/04/02 (Thu) 08:15 user Reminder about the crane.");
        m.append(1, "2026-04-02 Jean Petit : Bonjour.");
        let told = |i: usize| (m.statements[i].text.as_str(), m.statements[i].label);
        assert_eq!(told(0), ("John: Good news.", 1));
        assert_eq!(told(1), ("I sold the crane.", 0));
        assert_eq!(told(2), ("Reminder about the crane.", 0));
        assert_eq!(told(3).1, 2);
    }
    #[test]
    fn provenance_and_voice() {
        let mut m = Memory::default();
        m.append(
            4,
            "2023/05/30 (Tue) 20:27 user I adopted a cat named Milo. Any tips? .",
        );
        m.append(4, "2023/05/30 (Tue) 20:27 assistant A cat needs water. .");
        assert_eq!(m.statements.len(), 3);
        assert_eq!(m.statements[0].text, "I adopted a cat named Milo.");
        assert_eq!(m.statements[0].day, calendar::valid(2023, 5, 30));
        let t = m.terms("Which cat did I adopt?", Voice::User);
        let h = m.search(&t, Voice::User);
        assert_eq!(h[0].statement, 0);
        assert!(h[0].own > 0.99 && h.iter().all(|v| m.statements[v.statement].user));
    }
    #[test]
    fn an_unknown_entity_keeps_its_weight() {
        let mut m = Memory::default();
        m.append(1, "I booked a flat in Porto.");
        let t = m.terms("a flat in Sacramento", Voice::User);
        assert!(m.search(&t, Voice::User)[0].score < 0.8);
    }
}
