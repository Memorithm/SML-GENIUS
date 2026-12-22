//! Optional evidence gate on the native directed readout. Inputs are only p/h.
//! Byte positions in the original premise survive Unicode and repeated text.
use super::{Answer, Bank, Inference, Policy, Result, Variant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rule {
    Statement,
    Opposite,
    Conjunct,
    OppositeConjunct,
    Voice,
    Count,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Proof {
    pub start: usize,
    pub end: usize,
    pub rule: Rule,
    pub class: u8,
}

impl Proof {
    pub fn compatible(&self, native: u8) -> bool {
        matches!(self.rule, Rule::Statement | Rule::Opposite | Rule::Count) || native == self.class
    }
    pub fn passage<'a>(&self, premise: &'a str) -> Option<&'a str> {
        premise.get(self.start..self.end)
    }
    /// Recompute on the complete text, including competing statements.
    /// This checks the linguistic rule, not the bank provenance.
    pub fn verify(&self, premise: &str, hypothesis: &str) -> bool {
        find(premise, hypothesis, self.class) == Some(*self)
    }
}

pub struct Justified {
    pub raw: Answer,
    pub class: u8,
    pub proof: Option<Proof>,
}

impl Inference {
    /// Keep a direct assertion or its explicit complement. Require agreement
    /// with the native prediction for weaker (voice or clause) projections.
    /// Without an unopposed witness even a high score is insufficient.
    pub fn predict_justified(
        &self,
        p: &str,
        h: &str,
        bank: &Bank,
        policy: &Policy,
    ) -> Result<Justified> {
        let raw = self.predict_relations(p, h, bank, policy, Variant::Relations)?;
        let proof = find(p, h, raw.class);
        Ok(Justified {
            class: proof.map_or(1, |v| v.class),
            raw,
            proof,
        })
    }
}

fn words(s: &str) -> Vec<String> {
    s.trim()
        .trim_end_matches(['.', '!', ';'])
        .trim()
        .replace('’', "'")
        .to_lowercase()
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}
fn contains(w: &[String], list: &[&str]) -> bool {
    w.iter().any(|v| list.contains(&v.as_str()))
}

// Do not project truth through an attitude, quotation, condition or disjunction.
// Retain punctuation, argument order, dates and restrictive modifiers.
fn embedded(w: &[String]) -> bool {
    contains(
        w,
        &[
            "thinks",
            "thought",
            "think",
            "believes",
            "believed",
            "suspects",
            "rumour",
            "rumor",
            "asked",
            "implies",
            "heard",
            "doubt",
            "denies",
            "wish",
            "suppose",
            "assume",
            "ask",
            "pense",
            "croit",
            "doute",
            "demande",
            "accuse",
            "estime",
            "prétendu",
            "croire",
            "necessarily",
            "forcément",
            "nécessairement",
            "exactly",
            "exactement",
            "if",
            "unless",
            "either",
            "or",
            "si",
            "sinon",
            "ou",
            "soit",
            "whether",
            "would",
            "could",
            "might",
            "may",
            "must",
            "maybe",
            "peut",
            "pourrait",
            "aurait",
            "serait",
            "peut-être",
            "that",
            "que",
            "qu'il",
            "qu'elle",
            "says",
            "said",
            "reports",
            "claims",
            "suggests",
            "dit",
            "affirme",
            "prétend",
            "selon",
            "imagine",
            "possibly",
            "probablement",
            "perhaps",
            "allegedly",
            "seems",
            "semble",
            "alleged",
            "possible",
            "likely",
            "probably",
        ],
    )
}
fn complex(w: &[String]) -> bool {
    embedded(w)
        || contains(
            w,
            &[
                "and",
                "et",
                "mais",
                "but",
                "because",
                "car",
                "parce",
                "donc",
                "so",
                "since",
                "when",
                "quand",
                "après",
                "avant",
                "before",
                "after",
                "puis",
                "then",
                "while",
                "qui",
                "who",
                "which",
                "where",
                "dont",
                "whose",
                "without",
                "sans",
                "jamais",
                "never",
                "no",
                "none",
                "only",
                "seulement",
                "every",
                "each",
                "some",
                "all",
                "tous",
                "chaque",
                "aucun",
                "plus",
                "ni",
                "always",
                "toujours",
                "often",
                "parfois",
                "again",
                "encore",
                "than",
                "moins",
            ],
        )
        || w.iter()
            .any(|t| t.contains([',', ':', '(', ')']) || t.starts_with("qu'"))
}

fn past(v: &str) -> String {
    let irregular = match v {
        "know" => "knew",
        "be" => "was",
        "have" => "had",
        "do" => "did",
        "make" => "made",
        "write" => "wrote",
        "read" => "read",
        "take" => "took",
        "give" => "gave",
        "send" => "sent",
        "see" => "saw",
        "find" => "found",
        "buy" => "bought",
        "bring" => "brought",
        "hold" => "held",
        "lead" => "led",
        "meet" => "met",
        "pay" => "paid",
        "leave" => "left",
        "build" => "built",
        "run" => "ran",
        "win" => "won",
        "lose" => "lost",
        "choose" => "chose",
        "speak" => "spoke",
        "drive" => "drove",
        "go" => "went",
        "get" => "got",
        "keep" => "kept",
        "put" => "put",
        "cut" => "cut",
        "sit" => "sat",
        "stand" => "stood",
        "wear" => "wore",
        "draw" => "drew",
        "sing" => "sang",
        "break" => "broke",
        "begin" => "began",
        "sell" => "sold",
        "show" => "showed",
        _ => {
            return if v.ends_with('e') {
                format!("{v}d")
            } else if consonant_y(v) {
                format!("{}ied", &v[..v.len() - 1])
            } else {
                format!("{v}ed")
            }
        }
    };
    irregular.into()
}
fn consonant_y(v: &str) -> bool {
    v.strip_suffix('y')
        .is_some_and(|s| !s.ends_with(['a', 'e', 'i', 'o', 'u']))
}
fn third(v: &str) -> String {
    if v == "have" {
        return "has".into();
    }
    if consonant_y(v) {
        format!("{}ies", &v[..v.len() - 1])
    } else if v.ends_with(['s', 'x', 'z', 'o']) || v.ends_with("ch") || v.ends_with("sh") {
        format!("{v}es")
    } else {
        format!("{v}s")
    }
}

// Remove exactly one finite negation, with the original subject and all
// complements still in place. Never erase a negation on both sides.
fn subject(w: &[String]) -> bool {
    let Some(s) = w.first() else { return false };
    if matches!(
        s.as_str(),
        "the"
            | "le"
            | "la"
            | "les"
            | "ce"
            | "ces"
            | "cette"
            | "this"
            | "that"
            | "those"
            | "these"
            | "my"
            | "son"
            | "sa"
    ) {
        return w.len() >= 2
            && !contains(
                w,
                &[
                    "is", "are", "has", "was", "does", "est", "a", "ne", "n'est", "did", "will",
                    "ont", "sont", "to", "can",
                ],
            );
    }
    w.len() == 1
        && !matches!(
            s.as_str(),
            "a" | "an"
                | "un"
                | "une"
                | "des"
                | "there"
                | "nobody"
                | "everyone"
                | "someone"
                | "nothing"
                | "on"
                | "personne"
        )
        && !s.chars().any(|c| c.is_numeric())
}

fn positive(w: &[String]) -> Option<Vec<String>> {
    if complex(w) {
        return None;
    }
    let mut out = w.to_vec();
    let mut negs = w
        .iter()
        .enumerate()
        .filter(|(_, t)| matches!(t.as_str(), "pas" | "not") || t.ends_with("n't"));
    let (i, t) = negs.next()?;
    if negs.next().is_some() || i == 0 {
        return None;
    }
    if t == "pas" {
        if i >= 3 && w[i - 2] == "ne" && subject(&w[..i - 2]) {
            out.remove(i);
            out.remove(i - 2);
        } else if i >= 2 && subject(&w[..i - 1]) {
            let v = w[i - 1].strip_prefix("n'")?;
            if v.is_empty() {
                return None;
            }
            out.remove(i);
            out[i - 1] = v.into();
        } else {
            return None;
        }
    } else {
        let (k, aux) = if t == "not" {
            (i - 1, w[i - 1].as_str())
        } else {
            (i, t.strip_suffix("n't")?)
        };
        let v = w.get(i + 1)?;
        if !subject(&w[..k])
            || matches!(
                v.as_str(),
                "only" | "necessarily" | "just" | "always" | "really"
            )
        {
            return None;
        }
        let verb = match aux {
            "does" => third(v),
            "did" => past(v),
            "do" => v.clone(),
            "is" | "am" | "are" | "was" | "were" | "will" | "has" | "have" | "had" | "can" => {
                aux.into()
            }
            _ => return None,
        };
        let end = if matches!(aux, "do" | "does" | "did") {
            i + 1
        } else {
            i
        };
        out.splice(k..=end, [verb]);
    }
    Some(out)
}

fn opposite(a: &[String], b: &[String]) -> bool {
    positive(a).is_some_and(|v| v == b) || positive(b).is_some_and(|v| v == a)
}

// Match an explicit by/par agent and patient, with no omission of modifiers.
// Keep tense. For French, accept only regular -er participles.
fn passive(w: &[String], active: &[String]) -> bool {
    if complex(w)
        || complex(active)
        || contains(w, &["pas", "not"])
        || contains(active, &["pas", "not"])
    {
        return false;
    }
    let Some(i) = w.iter().position(|v| matches!(v.as_str(), "by" | "par")) else {
        return false;
    };
    if i < 3 || i + 1 == w.len() {
        return false;
    }
    let (patient, agent) = (&w[..i - 2], &w[i + 1..]);
    if active.len() != patient.len() + agent.len() + 1
        || !active.starts_with(agent)
        || !active.ends_with(patient)
    {
        return false;
    }
    let v = &active[agent.len()];
    let participle = &w[i - 1];
    let aux = w[i - 2].as_str();
    if w[i] == "par" {
        if !matches!(aux, "est" | "sont") {
            return false;
        }
        let base = participle.trim_end_matches('s').trim_end_matches('e');
        return base
            .strip_suffix('é')
            .is_some_and(|stem| v == &format!("{stem}e") || v == &format!("{stem}ent"));
    }
    let stem = match participle.as_str() {
        "drawn" => "draw",
        "given" => "give",
        "seen" => "see",
        "written" => "write",
        "taken" => "take",
        "known" => "know",
        "chosen" => "choose",
        "made" => "make",
        "built" => "build",
        "held" => "hold",
        "sent" => "send",
        _ => {
            let Some(base) = participle.strip_suffix("ed") else {
                return false;
            };
            if matches!(aux, "was" | "were") {
                return v == participle;
            }
            if !matches!(aux, "is" | "are") {
                return false;
            }
            return [base.to_owned(), format!("{base}e")]
                .iter()
                .any(|b| v == b || v == &third(b));
        }
    };
    match aux {
        "is" | "are" => v == stem || v == &third(stem),
        "was" | "were" => v == &past(stem),
        _ => false,
    }
}

// Only compare explicit counts with identical restrictor AND predicate.
// Unbounded bare numerals and overlapping ranges do not prove opposition.
fn cardinal(w: &[String]) -> Option<(u64, u64, &[String])> {
    let s = w.first()?.as_str();
    let (i, kind) = match (s, w.get(1)?.as_str()) {
        ("exactly" | "exactement", _) => (1, 0),
        ("at", "least") | ("au", "moins") => (2, 1),
        ("at", "most") | ("au", "plus") => (2, 2),
        _ => return None,
    };
    let n = w.get(i)?.parse::<u32>().ok()? as u64;
    let tail = &w[i + 1..];
    if tail.len() < 2
        || complex(tail)
        || contains(tail, &["not", "pas", "ne"])
        || tail.iter().any(|v| v.ends_with("n't"))
    {
        return None;
    }
    Some((
        if kind == 2 { 0 } else { n },
        if kind == 1 { u64::MAX } else { n },
        tail,
    ))
}
fn compare_counts(a: &[String], b: &[String]) -> Option<u8> {
    let (lo, hi, x) = cardinal(a)?;
    let (min, max, y) = cardinal(b)?;
    if x != y {
        return None;
    }
    if lo >= min && hi <= max {
        Some(0)
    } else if lo > max || hi < min {
        Some(2)
    } else {
        None
    }
}
fn support(a: &[String], b: &[String], part: bool) -> Option<(Rule, u8)> {
    if a == b {
        return Some((
            if part {
                Rule::Conjunct
            } else {
                Rule::Statement
            },
            0,
        ));
    }
    if opposite(a, b) {
        return Some((
            if part {
                Rule::OppositeConjunct
            } else {
                Rule::Opposite
            },
            2,
        ));
    }
    if !part {
        if let Some(c) = compare_counts(a, b) {
            return Some((Rule::Count, c));
        }
    }
    if !part && (passive(a, b) || passive(b, a)) {
        return Some((Rule::Voice, 0));
    }
    None
}

// Do not split off a bare noun phrase as an independent assertion.
fn independent(w: &[String]) -> bool {
    if w.len() < 2 || complex(w) {
        return false;
    }
    if w.len() == 2 {
        return !matches!(
            w[0].as_str(),
            "the"
                | "le"
                | "la"
                | "les"
                | "an"
                | "a"
                | "un"
                | "une"
                | "des"
                | "his"
                | "her"
                | "my"
                | "son"
                | "sa"
        ) && subject(&w[..1])
            && w[1].ends_with(['s', 'e', 'd', 't']);
    }
    true
}

fn find(p: &str, h: &str, proposal: u8) -> Option<Proof> {
    let quote = ['"', '“', '”', '«', '»', '‘'];
    if p.len() > 8192 || h.len() > 8192 || p.contains(quote) || h.contains(quote) || h.contains('?')
    {
        return None;
    }
    // Never restart in the middle of a name, decimal, reported quote or ellipsis.
    let lower = p.to_lowercase();
    if p.contains("..")
        || p.contains('…')
        || p.contains(" '")
        || p.starts_with('\'')
        || [
            "dr.", "mr.", "ms.", "st.", "mrs.", "prof.", "mme.", "mlle.", "etc.", "vs.", "e.g.",
            "i.e.",
        ]
        .iter()
        .any(|s| lower.split_whitespace().any(|token| token == *s))
        || lower
            .split_whitespace()
            .any(|s| s.ends_with('.') && s.chars().count() == 2)
    {
        return None;
    }
    let claim = words(h);
    if claim.len() < 2 || claim.iter().any(|t| t.ends_with(['.', '!', ';'])) {
        return None;
    }
    let mut best: Option<Proof> = None;
    let mut offset = 0;
    for segment in p.split_inclusive(['.', '?', '!', ';']) {
        let base = offset;
        offset += segment.len();
        if segment.ends_with('?')
            || p.get(offset..)?.starts_with(|c: char| !c.is_whitespace())
            || (base > 0 && !segment.starts_with(char::is_whitespace))
        {
            continue;
        }
        let sentence = segment.trim();
        let start = base + segment.len() - segment.trim_start().len();
        let a = words(sentence);
        if a.len() < 2 {
            continue;
        }
        let mut spans = vec![(0, sentence, false)];
        if !sentence.contains([':', '(', ')']) {
            let lc = sentence.to_ascii_lowercase();
            let links = [
                " and ",
                " et ",
                " but ",
                " mais ",
                " because ",
                " car ",
                " parce que ",
            ];
            let mut found = links
                .iter()
                .flat_map(|sep| lc.match_indices(sep).map(|(i, s)| (i, s.len())));
            if let Some((i, len)) = found.next() {
                let left = sentence[..i].trim_end_matches(',');
                let right = &sentence[i + len..];
                let (l, r) = (words(left), words(right));
                let causal = matches!(&lc[i..i + len], " because " | " car " | " parce que ");
                let negated =
                    contains(&a, &["not", "ne", "pas"]) || a.iter().any(|s| s.ends_with("n't"));
                if found.next().is_none()
                    && !(causal && negated)
                    && independent(&l)
                    && independent(&r)
                {
                    spans.push((0, left, true));
                    spans.push((i + len, right, true));
                }
            }
        }
        for (shift, text, part) in spans {
            let Some((rule, class)) = support(&words(text), &claim, part) else {
                continue;
            };
            let proof = Proof {
                start: start + shift,
                end: start + shift + text.len(),
                rule,
                class,
            };
            if let Some(old) = best {
                if old.class != class {
                    return None;
                }
                if old.compatible(1) || !proof.compatible(1) {
                    continue;
                }
            }
            best = Some(proof);
        }
    }
    best.filter(|w| w.compatible(proposal))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_bytes_and_tamper() {
        let p = "Été à Nice.  L’équipe n’a pas reçu le colis. Le hall est ouvert.";
        let h = "L’équipe a reçu le colis.";
        let mut witness = find(p, h, 0).unwrap();
        assert_eq!(witness.class, 2);
        assert_eq!(witness.passage(p), Some("L’équipe n’a pas reçu le colis."));
        assert!(witness.verify(p, h));
        assert!(!witness.verify(p, "L’équipe a reçu la lettre."));
        witness.start += 1;
        assert!(!witness.verify(p, h));
    }
    #[test]
    fn adverse_scopes_and_missing_proof() {
        for (p, h) in [
            (
                "The king respects the mayor.",
                "The mayor respects the king.",
            ),
            (
                "The road is closed. Snow fell.",
                "The road is closed because snow fell.",
            ),
            ("Ana ne danse pas. Jo dessine.", "Jo ne danse pas."),
            ("Si Paul revient, Marie gagne.", "Marie gagne."),
            ("I think Alex is not ready.", "I think Alex is ready."),
            ("A dog does not sleep.", "A dog sleeps."),
            ("I doubt Mr. Smith agrees.", "Smith agrees."),
            (
                "The pilot did not leave because the storm began.",
                "The storm began.",
            ),
            (
                "La porte est ouverte. La porte n’est pas ouverte.",
                "La porte est ouverte.",
            ),
            ("La lampe est verte ?", "La lampe est verte."),
            (
                "Eva says that the bus arrived and the store opened.",
                "The store opened.",
            ),
            ("At least 3 horses ran.", "At most 5 horses ran."),
            ("At least 3 horses ran.", "At least 2 horses walked."),
            ("Le sac est porté par Luc.", "Le sac porte Luc."),
            ("The report was signed by Sam.", "Sam signs the report."),
        ] {
            for suggested in 0..=2 {
                assert!(find(p, h, suggested).is_none(), "{p} / {h}")
            }
        }
    }
    #[test]
    fn explicit_negation_and_quantities() {
        for (p, h, c) in [
            ("The key didn't open the box.", "The key opened the box.", 2),
            ("Nora does not study maths.", "Nora studies maths.", 2),
            ("Jean ne voit pas Léa.", "Jean voit Léa.", 2),
            ("Le vent cause la panne.", "Le vent cause la panne.", 0),
            ("At least 9 birds arrived.", "At most 7 birds arrived.", 2),
            ("Exactement 9 bus partent.", "Au moins 7 bus partent.", 0),
        ] {
            assert_eq!(find(p, h, 1).unwrap().class, c)
        }
    }
    #[test]
    fn projection_also_needs_the_native_vote() {
        for (p, h, c) in [
            ("The map was drawn by Luis.", "Luis drew the map.", 0),
            ("La lampe est testée par Hugo.", "Hugo teste la lampe.", 0),
            (
                "Luc livre le pain mais Anna ne vend pas le café.",
                "Anna vend le café.",
                2,
            ),
            ("Ava smiles because the game ended.", "The game ended.", 0),
        ] {
            assert_eq!(find(p, h, c).map(|w| w.class), Some(c), "{p}");
            assert!(find(p, h, 1).is_none());
        }
    }
}
