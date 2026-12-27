//! Does one statement follow from another? The directed facts answer first
//! when they settle the claim. Otherwise boolean observations of the word
//! alignment vote for `follows`, `open` or `contradicts` with small integers.
use super::{
    kinds::Kinds,
    roles::{attitude, prove, tie, Fact, Parsed, Proof, Role, Standing, Tie},
    signature::Signatures,
    syntax::Syntax,
    text,
};

pub const CLASSES: usize = 3;
pub const BITS: u32 = 21;
const MAGIC: &[u8; 8] = b"SML25I01";
/// Words of a premise up to which a missing role is taken as evidence.
const SURE: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Follows,
    Open,
    Contradicts,
}
/// A pair of statements after syntax, ready for proof and for votes.
pub struct Pair {
    p: Parsed,
    h: Parsed,
    given: Vec<Fact>,
    claims: Vec<Fact>,
    /// Best premise word of every hypothesis word.
    link: Vec<(Tie, usize)>,
    proof: Option<Proof>,
}
/// Words that carry quantity, doubt or exclusivity.
const WEIGHTY: &[&str] = &[
    "all",
    "every",
    "each",
    "always",
    "only",
    "most",
    "many",
    "few",
    "some",
    "any",
    "no",
    "none",
    "never",
    "not",
    "n't",
    "more",
    "less",
    "least",
    "both",
    "nothing",
    "nobody",
    "may",
    "might",
    "could",
    "would",
    "should",
    "can",
    "must",
    "if",
    "tout",
    "tous",
    "toutes",
    "toujours",
    "seul",
    "seulement",
    "plupart",
    "beaucoup",
    "peu",
    "quelques",
    "certains",
    "aucun",
    "aucune",
    "jamais",
    "pas",
    "plus",
    "moins",
    "rien",
    "personne",
    "si",
    "peut",
    "pourrait",
    "doit",
    "devrait",
];
fn hash(s: &str) -> u32 {
    s.bytes().fold(0x811c_9dc5, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    })
}
fn mix(t: u32, a: u32, b: u32, c: u32) -> u32 {
    let mut h = t.wrapping_mul(0x9e37_79b1) ^ a.wrapping_mul(0x85eb_ca6b);
    h = (h ^ (h >> 15)).wrapping_mul(0xc2b2_ae35) ^ b.wrapping_mul(0x27d4_eb2f);
    h = (h ^ (h >> 13)).wrapping_mul(0x1656_67b1) ^ c.wrapping_mul(0x9e37_79b1);
    h = (h ^ (h >> 16)).wrapping_mul(0x85eb_ca6b);
    (h ^ (h >> 14)) >> (32 - BITS)
}
/// Category family: noun, name, adjective, verb, number, adverb, rest.
fn family(p: &Parsed, i: usize) -> u32 {
    match p.nodes[i].tag() {
        "NOUN" => 1,
        "PROPN" => 2,
        "ADJ" => 3,
        t if t.starts_with("VERB") => 4,
        "NUM" => 5,
        "ADV" => 6,
        _ => 0,
    }
}
// Preserve the historical combined decision for uncertain or same-language
// inputs. Distinct strong evidence must not make an English contraction use
// French elision or vice versa. A margin of two function-word/accent votes is
// deliberately only a syntactic guard, not a general language classifier.
fn pair_languages(p: &str, h: &str) -> (bool, bool) {
    let strong = |s: &str| {
        let (fr, en) = text::language_evidence(s);
        if fr >= en.saturating_add(2) {
            Some(true)
        } else if en >= fr.saturating_add(2) {
            Some(false)
        } else {
            None
        }
    };
    if let (Some(a), Some(b)) = (strong(p), strong(h)) {
        if a != b {
            return (a, b);
        }
    }
    let french = text::french(&format!("{p} {h}"));
    (french, french)
}
impl Pair {
    pub fn new(p: &str, h: &str, syntax: &Syntax, senses: &Signatures, kinds: &Kinds) -> Self {
        let (pf, hf) = pair_languages(p, h);
        let p = Parsed::new(p, pf, syntax, senses, kinds);
        let h = Parsed::new(h, hf, syntax, senses, kinds);
        Self::compare(p, h, senses, kinds)
    }
    pub(super) fn analyzed(p: &str, h: &str, analysis: &super::nir_analysis::Analysis) -> Self {
        let (pf, hf) = pair_languages(p, h);
        let r = &analysis.engine.reader;
        Self::compare(
            analysis.parse(p, pf),
            analysis.parse(h, hf),
            &r.senses,
            &r.kinds,
        )
    }
    fn compare(p: Parsed, h: Parsed, senses: &Signatures, kinds: &Kinds) -> Self {
        let (given, claims) = (p.facts(), h.facts());
        let link = (0..h.len())
            .map(|j| {
                let all = (0..p.len()).map(|i| (tie(&p, i, &h, j, senses, kinds), i));
                all.fold(
                    (Tie::None, usize::MAX),
                    |a, b| if b.0 > a.0 { b } else { a },
                )
            })
            .collect();
        let proof = claims
            .iter()
            .filter(|c| c.main)
            .map(|c| prove(&p, &given, &h, c, senses, kinds))
            .min();
        Self {
            p,
            h,
            given,
            claims,
            link,
            proof,
        }
    }
    pub fn proof(&self) -> Option<Proof> {
        self.proof
    }
    /// Verdict of the word order alone, for a hypothesis that repeats words of
    /// a short premise. It settles sentences whose verb the parser misses.
    pub fn surface(&self) -> Option<Verdict> {
        const IF: &[&str] = &["if", "unless", "si", "s"];
        const WHO: &[&str] = &["who", "which", "that", "qui"];
        const NOT: &[&str] = &["not", "n't", "pas", "never", "jamais"];
        const HELP: &[&str] = &["do", "does", "did", "ne", "n", "a", "est"];
        let word = |x: &'_ Parsed| -> Vec<String> {
            let n = x.nodes.iter().map(|n| n.word.lower.clone());
            n.filter(|w| w.chars().any(char::is_alphanumeric)).collect()
        };
        let (p, h) = (word(&self.p), word(&self.h));
        let is = |w: Option<&String>, l: &[&str]| w.is_some_and(|w| l.contains(&w.as_str()));
        // An assertion about one action is silent about a different one.
        // Restrict this to two affirmative words on each side. Do not
        // override a lexical link, a directed proof or explicit negation.
        if let ([actor, action], [subject, predicate]) = (p.as_slice(), h.as_slice()) {
            let plain = |word: &str| {
                word.chars().all(char::is_alphabetic)
                    && !text::stop(word)
                    && !WEIGHTY.contains(&word)
            };
            if actor == subject
                && action != predicate
                && plain(action)
                && plain(predicate)
                && !matches!(self.proof, Some(Proof::Proved | Proof::Opposed))
                && self
                    .h
                    .nodes
                    .iter()
                    .position(|n| n.word.lower == *predicate)
                    .is_some_and(|j| self.link[j].0 == Tie::None)
            {
                return Some(Verdict::Open);
            }
        }
        if h.len() < 2 || p.len() <= h.len() || p.len() > SURE {
            return None;
        }
        let find = |p: &[String]| (0..=p.len() - h.len()).find(|&k| p[k..].starts_with(&h));
        if let Some(k) = find(&p) {
            let (before, after) = (&p[..k], &p[k + h.len()..]);
            // "if A, B", "B if A", "A or B" assert neither A nor B.
            if is(p.first(), IF) && k > 0 || is(before.last(), IF) || is(after.first(), IF) {
                return Some(Verdict::Open);
            }
            if is(before.last(), &["or", "ou"]) && after.is_empty()
                || k == 0 && is(after.first(), &["or", "ou"])
            {
                return Some(Verdict::Open);
            }
            // "the guard who saw the visitor left": the visitor did not.
            let who = before.iter().rposition(|w| WHO.contains(&w.as_str()));
            let link = |w: &String| matches!(w.as_str(), "and" | "et" | "that" | "que" | "but");
            if who.is_some_and(|i| i > 0 && i + 1 < k && !before[i + 1..].iter().any(link))
                && after.is_empty()
            {
                return Some(Verdict::Open);
            }
            // "the client believes that A".
            let that = is(before.last(), &["that", "que", "qu"]);
            let verb = before.len().checked_sub(2).map(|i| text::lemma(&before[i]));
            if that && verb.is_some_and(|v| attitude(&v)) {
                return Some(Verdict::Open);
            }
        }
        // "the guard who saw the visitor left": the guard saw the visitor.
        if let Some(i) = p.iter().position(|w| WHO.contains(&w.as_str())) {
            let mut q = p.clone();
            q.remove(i);
            if i > 1 && q.starts_with(&h) && q.len() > h.len() && !is(q.get(h.len()), &["or", "ou"])
            {
                return Some(Verdict::Follows);
            }
        }
        // The same words, but one side denies them.
        let bare = |v: &[String]| -> Vec<String> {
            let kept = v.iter().filter(|w| !NOT.contains(&w.as_str()));
            let kept = kept.filter(|w| !HELP.contains(&w.as_str()));
            kept.map(|w| text::lemma(w)).collect()
        };
        let no = |v: &[String]| v.iter().filter(|w| NOT.contains(&w.as_str())).count();
        (no(&p) + no(&h) == 1 && bare(&p) == bare(&h)).then_some(Verdict::Contradicts)
    }
    /// Every content word of the hypothesis occurs in the premise.
    pub fn covered(&self) -> bool {
        (0..self.h.len()).all(|j| !self.h.content(j) || self.link[j].0 == Tie::Same)
    }
    /// Nothing of the hypothesis is new to the premise.
    fn supported(&self) -> bool {
        (0..self.h.len()).all(|j| !self.h.content(j) || self.link[j].0 >= Tie::Wider)
    }
    pub fn features(&self, senses: &Signatures, out: &mut Vec<u32>) {
        out.clear();
        let (p, h) = (&self.p, &self.h);
        let proof = self.proof.map_or(9, |v| v as u32);
        let word = |x: &Parsed, i: usize| hash(&x.lemma[i]);
        let no = |x: &Parsed| (0..x.len()).filter(|&i| x.negated(i)).count().min(2) as u32;
        let (np, nh) = (no(p), no(h));
        let polarity = np * 3 + nh;
        let content: Vec<usize> = (0..h.len()).filter(|&j| h.content(j)).collect();
        let missing: Vec<usize> = content
            .iter()
            .copied()
            .filter(|&j| self.link[j].0 < Tie::Wider)
            .collect();
        let free: Vec<usize> = (0..p.len())
            .filter(|&i| p.content(i) && !self.link.iter().any(|l| l.1 == i && l.0 >= Tie::Wider))
            .collect();
        let miss = missing.len().min(5) as u32;
        let share = if content.is_empty() {
            9
        } else {
            (missing.len() * 4).div_ceil(content.len()) as u32
        };
        let mut add = |t: u32, a: u32, b: u32, c: u32| out.push(mix(t, a, b, c));
        add(1, 0, 0, 0);
        add(2, proof, 0, 0);
        add(3, proof, polarity, 0);
        add(4, proof, miss, 0);
        add(5, miss, share, 0);
        add(6, polarity, miss, 0);
        add(7, share, polarity, proof);
        add(
            8,
            (p.len() / 4).min(10) as u32,
            (h.len() / 3).min(8) as u32,
            0,
        );
        let french = u32::from(!h.is_empty() && text::french(&h.lemma.join(" ")));
        add(9, french, 0, 0);
        // Hypothesis words, alone and in order.
        for j in 0..h.len() {
            let w = hash(&h.nodes[j].word.lower);
            let next = h.nodes.get(j + 1).map_or(1, |n| hash(&n.word.lower));
            add(10, w, 0, 0);
            add(11, w, next, 0);
            add(12, w, u32::from(self.link[j].0 >= Tie::Wider), 0);
        }
        for &j in &missing {
            let m = senses.get(&h.nodes[j].word.lower);
            let f = family(h, j);
            let role = hash(h.nodes[j].label());
            add(13, word(h, j), 0, 0);
            add(14, m.fine.into(), f, 0);
            add(15, f, role, 0);
            add(16, f, miss, 0);
            let near = free
                .iter()
                .map(|&i| (senses.get(&p.nodes[i].word.lower).similarity(&m), i))
                .max_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((s, i)) = near {
                let level = (s.max(0.) * 10.) as u32;
                add(17, level, f, 0);
                add(18, level, f, miss);
                add(19, word(p, i), word(h, j), 0);
                add(
                    20,
                    senses.get(&p.nodes[i].word.lower).fine.into(),
                    m.fine.into(),
                    0,
                );
                add(
                    21,
                    u32::from(p.nodes[i].label == h.nodes[j].label),
                    level,
                    f,
                );
            } else {
                add(22, f, miss, 0);
            }
            for &i in &free {
                if family(p, i) == f {
                    let a = senses.get(&p.nodes[i].word.lower);
                    add(23, word(p, i), word(h, j), 0);
                    add(24, a.coarse.into(), m.coarse.into(), f);
                    if p.nodes[i].label == h.nodes[j].label {
                        add(25, a.fine.into(), m.fine.into(), role);
                    }
                }
            }
        }
        for &j in &content {
            let (t, i) = self.link[j];
            if t >= Tie::Near && i < p.len() {
                let same = u32::from(p.nodes[i].label == h.nodes[j].label);
                add(26, t as u32, family(h, j), same);
                add(
                    27,
                    t as u32,
                    hash(h.nodes[j].label()),
                    hash(p.nodes[i].label()),
                );
                add(
                    28,
                    u32::from(p.negated(i)) * 2 + u32::from(h.negated(j)),
                    family(h, j),
                    0,
                );
            }
        }
        // Weighty words on one side only, and their pairs.
        let weigh = |x: &Parsed| -> Vec<u32> {
            let mut v: Vec<u32> = x
                .nodes
                .iter()
                .filter(|n| WEIGHTY.contains(&n.word.lower.as_str()))
                .map(|n| hash(&n.word.lower))
                .collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        let (a, b) = (weigh(p), weigh(h));
        for &v in b.iter().filter(|v| !a.contains(v)) {
            add(29, v, 0, 0);
            add(30, v, share, 0);
            for &u in a.iter().filter(|u| !b.contains(u)) {
                add(31, u, v, 0);
            }
        }
        for &u in a.iter().filter(|u| !b.contains(u)) {
            add(32, u, 0, 0);
        }
        // The main claim against each fact of the premise with the same action.
        let main = self.claims.iter().find(|c| c.main);
        if let Some(c) = main {
            let own = |r: Role, f: &Fact| f.parts.iter().find(|x| x.0 == r).map(|x| x.1);
            for r in [Role::Agent, Role::Patient, Role::Other] {
                let t = own(r, c).map_or(7, |j| self.link[j].0 as u32);
                add(33, r as u32, t, self.link[c.verb].0 as u32);
                add(34, r as u32, t, proof);
            }
            let linked = self.given.iter().find(|f| f.verb == self.link[c.verb].1);
            let state = linked.map_or(9, |f| {
                u32::from(f.negative != c.negative) * 2 + u32::from(f.standing == Standing::Open)
            });
            add(35, state, self.link[c.verb].0 as u32, miss);
            add(36, state, polarity, share);
            add(37, word(h, c.verb), state, 0);
        }
        out.sort_unstable();
        out.dedup();
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Judge {
    votes: Vec<i8>,
}
impl Judge {
    pub fn new(votes: Vec<i8>) -> Option<Self> {
        (votes.len() == CLASSES << BITS).then_some(Self { votes })
    }
    pub fn encode(&self) -> Vec<u8> {
        MAGIC
            .iter()
            .copied()
            .chain(self.votes.iter().map(|v| *v as u8))
            .collect()
    }
    pub fn decode(b: &[u8]) -> Option<Self> {
        Self::new(b.strip_prefix(MAGIC)?.iter().map(|v| *v as i8).collect())
    }
    /// Sum of the votes of each class.
    pub fn votes(&self, pair: &Pair, senses: &Signatures) -> [i32; CLASSES] {
        let mut f = Vec::new();
        pair.features(senses, &mut f);
        self.direct(f)
    }

    fn direct(&self, f: Vec<u32>) -> [i32; CLASSES] {
        let mut out = [0; CLASSES];
        for i in f {
            for (c, o) in out.iter_mut().enumerate() {
                *o += i32::from(self.votes[i as usize * CLASSES + c]);
            }
        }
        out
    }
    /// Exact vote reduction over already extracted indices. No text, evidence,
    /// or parser state enters the reduction. Reject a malformed or empty
    /// feature list instead of turning it into an implicit zero-vote result.
    pub fn votes_for_features(&self, features: &[u32]) -> Option<[i32; CLASSES]> {
        if self.votes.len() != CLASSES << BITS
            || features.is_empty()
            || features.last().is_some_and(|&f| f >= 1u32 << BITS)
            || features.windows(2).any(|w| w[0] >= w[1])
        {
            return None;
        }
        let mut out = [0i32; CLASSES];
        for &i in features {
            for (c, o) in out.iter_mut().enumerate() {
                *o = o.checked_add(i32::from(self.votes[i as usize * CLASSES + c]))?;
            }
        }
        Some(out)
    }

    fn rule_verdict(pair: &Pair) -> Option<Verdict> {
        if let Some(v) = pair.surface() {
            return Some(v);
        }
        match pair.proof {
            Some(Proof::Proved) if pair.supported() => Some(Verdict::Follows),
            Some(Proof::Opposed) if pair.supported() => Some(Verdict::Contradicts),
            // The same words in other roles, or under a condition, prove nothing.
            // Long sentences are left to the votes: their trees are less sure.
            Some(Proof::Swapped | Proof::Unsettled | Proof::Other)
                if pair.covered() && pair.p.len() <= SURE =>
            {
                Some(Verdict::Open)
            }
            _ => None,
        }
    }

    fn verdict_from_votes(v: [i32; CLASSES]) -> Verdict {
        if v[1] >= v[0].max(v[2]) {
            Verdict::Open
        } else if v[0] >= v[2] {
            Verdict::Follows
        } else {
            Verdict::Contradicts
        }
    }

    pub fn judge(&self, pair: &Pair, senses: &Signatures) -> Verdict {
        Self::rule_verdict(pair)
            .unwrap_or_else(|| Self::verdict_from_votes(self.votes(pair, senses)))
    }

    pub(super) fn measured(
        &self,
        pair: &Pair,
        analysis: &super::nir_analysis::Analysis,
        p: &str,
        h: &str,
    ) -> Verdict {
        let senses = &analysis.engine.reader.senses;
        if !analysis.profiling() {
            return self.judge(pair, senses);
        }
        Self::rule_verdict(pair).unwrap_or_else(|| {
            let mut f = Vec::new();
            let start = std::time::Instant::now();
            pair.features(senses, &mut f);
            analysis.record("nli_features", start, f.len() * size_of::<u32>(), || {
                super::nir_analysis::hint((p, h))
            });
            let identity = super::nir_analysis::hint(&f);
            let start = std::time::Instant::now();
            let votes = self.direct(f);
            analysis.record("direct_votes", start, size_of_val(&votes), || identity);
            Self::verdict_from_votes(votes)
        })
    }

    /// Only the vote branch is delegated. Existing surface/proof decisions
    /// retain priority. A refused reduction is propagated, never replaced by
    /// the historical vote implementation.
    pub fn judge_with_votes<E>(
        &self,
        pair: &Pair,
        senses: &Signatures,
        reduce: impl FnOnce(&[u32]) -> Result<[i32; CLASSES], E>,
    ) -> Result<Verdict, E> {
        if let Some(v) = Self::rule_verdict(pair) {
            return Ok(v);
        }
        let mut features = Vec::new();
        pair.features(senses, &mut features);
        reduce(&features).map(Self::verdict_from_votes)
    }
}

#[cfg(test)]
mod language_tests {
    use super::super::syntax::{Forms, Votes, ARC_BITS, ARC_ROW, TAG_BITS, TAG_ROW};
    use super::*;

    #[test]
    fn a_new_action_is_open_even_with_adversarial_votes() {
        let senses = Signatures::default();
        let kinds = Kinds::default();
        let votes = Votes {
            tag: vec![0; TAG_ROW << TAG_BITS],
            arc: vec![0; ARC_ROW << ARC_BITS],
        };
        let syntax = Syntax::new([votes.clone(), votes], Default::default()).unwrap();
        let judge = Judge::new(vec![0; CLASSES << BITS]).unwrap();
        for (premise, hypothesis) in [
            ("Eve sings.", "Eve dances."),
            ("Noémie cuisine.", "Noémie saute."),
        ] {
            let pair = Pair::new(premise, hypothesis, &syntax, &senses, &kinds);
            assert_eq!(
                judge.judge_with_votes(&pair, &senses, |_| Ok::<_, ()>([0, 0, 90])),
                Ok(Verdict::Open)
            );
        }
        let denied = Pair::new("Eve does not sing.", "Eve sings.", &syntax, &senses, &kinds);
        assert_eq!(judge.judge(&denied, &senses), Verdict::Contradicts);
        let same = Pair::new("Mina plays.", "Mina plays.", &syntax, &senses, &kinds);
        assert_ne!(same.surface(), Some(Verdict::Open));
    }

    #[test]
    fn mixed_pair_preserves_each_strong_language_tokenization() {
        let en = "The operator didn't start the unit.";
        let fr =
            "L’opérateur ne l’a pas démarrée et il ne la remet pas en marche quand elle est ici.";
        assert!(text::french(&format!("{en} {fr}")));
        assert_eq!(pair_languages(en, fr), (false, true));
        assert_eq!(pair_languages(fr, en), (true, false));
        for (p, h) in [(en, "motor"), (fr, "moteur"), (en, en), (fr, fr)] {
            let old = text::french(&format!("{p} {h}"));
            assert_eq!(pair_languages(p, h), (old, old));
        }
        let senses = Signatures::default();
        let kinds = Kinds::default();
        let votes = Votes {
            tag: vec![0; TAG_ROW << TAG_BITS],
            arc: vec![0; ARC_ROW << ARC_BITS],
        };
        let syntax =
            Syntax::new([votes.clone(), votes], [Forms::default(), Forms::default()]).unwrap();
        let pair = Pair::new(en, fr, &syntax, &senses, &kinds);
        assert!(pair.p.nodes.iter().any(|n| n.word.lower == "n't"));
        let reversed = Pair::new(fr, en, &syntax, &senses, &kinds);
        assert!(reversed.h.nodes.iter().any(|n| n.word.lower == "n't"));
    }
}
