//! Text features shared by Tutor and the inference path. No corpus or answer
//! identifier. The high-precision reader is deliberately partial.
use super::super::{flag, polarity, quantifier, tokens, Encoding};

pub(crate) const WIDTH: usize = 1 << 18;
pub(crate) struct Evidence {
    pub introduced: bool,
    pub features: Vec<u32>,
    pub family: usize,
    pub direct: Option<u8>,
    pub fold: usize,
}

// Feature hashing only. SHA-256 binds all files and revisions separately.
fn index(words: &[&str]) -> u32 {
    let mut hash = 2166136261u32;
    for w in words {
        for b in w.bytes().chain([255]) {
            hash = (hash ^ u32::from(b)).wrapping_mul(16777619);
        }
    }
    hash
}
fn article(s: &str) -> bool {
    matches!(s, "the" | "le" | "la" | "les")
}
fn preposition(s: &str) -> bool {
    matches!(
        s,
        "by" | "near"
            | "beside"
            | "behind"
            | "with"
            | "under"
            | "above"
            | "on"
            | "in"
            | "at"
            | "devant"
            | "derrière"
            | "avec"
            | "sous"
            | "sur"
            | "dans"
            | "par"
    )
}
fn auxiliary(s: &str) -> bool {
    matches!(
        s,
        "am" | "are"
            | "is"
            | "was"
            | "were"
            | "be"
            | "been"
            | "do"
            | "does"
            | "did"
            | "est"
            | "sont"
            | "étaient"
            | "était"
            | "été"
            | "a"
            | "ont"
            | "avait"
    )
}
fn content(s: &str) -> bool {
    !article(s)
        && !preposition(s)
        && !auxiliary(s)
        && !matches!(
            s,
            "an" | "to"
                | "of"
                | "de"
                | "du"
                | "des"
                | "un"
                | "une"
                | "and"
                | "or"
                | "et"
                | "ou"
                | "not"
                | "ne"
                | "pas"
                | "n"
                | "l"
                | "d"
                | "s"
        )
}

fn lemma(s: &str) -> &str {
    match s {
        "saw" | "seen" => "see",
        "took" | "taken" => "take",
        "gave" | "given" => "give",
        "held" => "hold",
        "made" => "make",
        "bought" => "buy",
        "taught" => "teach",
        "built" => "build",
        "drove" | "driven" => "drive",
        "wore" | "worn" => "wear",
        "ran" => "run",
        "wrote" | "written" => "write",
        "ate" | "eaten" => "eat",
        "enfants" => "enfant",
        "men" => "man",
        "women" => "woman",
        "children" => "child",
        "people" => "person",
        "better" => "good",
        _ if s.len() > 4 => {
            let v = s.strip_suffix('s').unwrap_or(s);
            let v = v
                .strip_suffix("ing")
                .or_else(|| v.strip_suffix("ed"))
                .or_else(|| v.strip_suffix("ée"))
                .or_else(|| v.strip_suffix('é'))
                .unwrap_or(v);
            let v = v.strip_suffix('e').unwrap_or(v);
            if v.len() > 3
                && v.as_bytes().last() == v.as_bytes().get(v.len() - 2)
                && v.ends_with(['p', 'n', 't'])
            {
                &v[..v.len() - 1]
            } else {
                v
            }
        }
        _ => s,
    }
}

#[derive(Clone, Copy)]
struct Event<'a> {
    agent: &'a str,
    verb: &'a str,
    patient: &'a str,
    modifier: Option<&'a str>,
    negative: bool,
    passive: bool,
}
// Definite noun phrases, at most one explicit prepositional adjunct.
// Decline coordinated, modal, relative and conditional clauses.
fn event<'a>(w: &'a [String]) -> Option<Event<'a>> {
    if !(5..=13).contains(&w.len())
        || quantifier(w) != 0
        || flag(
            w,
            &[
                "if",
                "si",
                "unless",
                "and",
                "et",
                "or",
                "ou",
                "that",
                "qui",
                "que",
                "which",
                "who",
                "only",
                "seulement",
                "because",
                "car",
                "before",
                "after",
                "après",
                "avant",
            ],
        )
    {
        return None;
    }
    let mut k = 0;
    let mut modifier = None;
    let np = |k: &mut usize, adjunct: &mut Option<&'a str>| -> Option<&'a str> {
        if !article(w.get(*k)?) {
            return None;
        }
        let head = w.get(*k + 1)?.as_str();
        if !content(head) {
            return None;
        }
        *k += 2;
        if w.get(*k).is_some_and(|v| preposition(v)) && w.get(*k + 1).is_some_and(|v| article(v)) {
            if adjunct.is_some() {
                return None;
            }
            *adjunct = Some(w.get(*k + 2)?);
            *k += 3;
        }
        Some(head)
    };
    let subject = np(&mut k, &mut modifier)?;
    let start = k;
    while w
        .get(k)
        .is_some_and(|v| auxiliary(v) || matches!(v.as_str(), "not" | "ne" | "n" | "pas"))
    {
        k += 1;
    }
    let verb = w.get(k)?.as_str();
    if !content(verb) || !verb.chars().all(char::is_alphabetic) {
        return None;
    }
    k += 1;
    if w.get(k).is_some_and(|v| v == "pas") {
        k += 1;
    }
    let passive = w.get(k).is_some_and(|v| matches!(v.as_str(), "by" | "par"));
    if passive {
        if !flag(
            &w[start..k],
            &[
                "is", "are", "was", "were", "est", "sont", "été", "était", "étaient",
            ],
        ) {
            return None;
        }
        k += 1;
    }
    let object = np(&mut k, &mut modifier)?;
    if k != w.len() || subject == object || modifier == Some(subject) || modifier == Some(object) {
        return None;
    }
    let (agent, patient) = if passive {
        (object, subject)
    } else {
        (subject, object)
    };
    Some(Event {
        agent,
        verb,
        patient,
        modifier,
        negative: polarity(w),
        passive,
    })
}
fn directed(p: &[String], h: &[String]) -> Option<u8> {
    let a = event(p)?;
    let b = event(h)?;
    if b.modifier.is_some()
        || a.verb != b.verb && (a.passive == b.passive || lemma(a.verb) != lemma(b.verb))
    {
        return None;
    }
    if a.agent == b.agent && a.patient == b.patient {
        return Some(if a.negative == b.negative { 0 } else { 2 });
    }
    if a.negative
        || b.negative
        || matches!(
            a.verb,
            "meet" | "meets" | "met" | "marry" | "married" | "equals" | "épouse" | "rencontre"
        )
    {
        return None;
    }
    // A different direction is not by itself a contradiction.
    let reverse = a.agent == b.patient && a.patient == b.agent;
    let displaced = a.modifier.is_some_and(|m| {
        (b.agent == m && b.patient == a.patient) || (b.patient == m && b.agent == a.agent)
    });
    (reverse || displaced).then_some(1)
}
fn add(features: &mut Vec<u32>, items: &[&str]) {
    features.push(index(items) % WIDTH as u32);
}
fn words(w: &[String]) -> Vec<&str> {
    w.iter()
        .map(String::as_str)
        .filter(|s| content(s))
        .map(lemma)
        .filter(|v| !v.is_empty())
        .collect()
}

pub(crate) fn evidence(p: &str, h: &str, e: &Encoding) -> Evidence {
    let (p, h) = (tokens(p), tokens(h));
    let fold = (index(&p.iter().map(String::as_str).collect::<Vec<_>>()) >> 30) as usize;
    let direct = directed(&p, &h);
    let family = if polarity(&p) != polarity(&h) {
        0
    } else if quantifier(&p) != quantifier(&h)
        || super::super::operator(&p) != super::super::operator(&h)
    {
        1
    } else if e.overlap() >= 12 {
        2
    } else {
        3
    };
    let (a, b) = (words(&p), words(&h));
    let mut features = Vec::new();
    let mut shared = 0;
    let mut inversions = 0;
    let mut unmatched = Vec::new();
    let mut absent = Vec::new();
    let mut previous = None;
    let mut adjacent = 0;
    let mut roles = 0;
    let mut positions = std::collections::BTreeMap::new();
    for (i, &w) in a.iter().enumerate() {
        positions.entry(w).or_insert(i);
    }
    let target = b.iter().copied().collect::<std::collections::BTreeSet<_>>();
    for &w in &a {
        if !target.contains(w) {
            absent.push(w);
        }
    }
    for (j, &s) in b.iter().enumerate() {
        if let Some(&i) = positions.get(s) {
            shared += 1;
            if let Some(k) = previous {
                inversions += usize::from(i < k);
                adjacent += usize::from(i == k + 1);
            }
            previous = Some(i);
            roles += usize::from((i == 0 && j == 0) || (i + 1 == a.len() && j + 1 == b.len()));
        } else {
            unmatched.push(s);
        }
    }
    for &w in unmatched.iter().take(12) {
        add(&mut features, &["introduced", w]);
    }
    for &w in absent.iter().take(12) {
        add(&mut features, &["removed", w]);
    }
    // Direction matters. A lexical substitution is scoped to the aligned pair.
    for &u in absent.iter().take(4) {
        for &v in unmatched.iter().take(4) {
            add(&mut features, &["substitute", u, v]);
        }
    }
    for pair in b.windows(2).take(16) {
        let novel = !a.windows(2).any(|x| x == pair);
        if novel {
            add(&mut features, &["edge", pair[0], pair[1]]);
        }
    }
    let novel = unmatched.len().min(7);
    let ratio = 8 * shared / b.len().max(1);
    let bad_number = unmatched
        .iter()
        .any(|w| w.bytes().any(|v| v.is_ascii_digit()));
    let pair_neg = usize::from(polarity(&p)) * 2 + usize::from(polarity(&h));
    let p_quant = quantifier(&p);
    let h_quant = quantifier(&h);
    let fields = [
        0,
        ratio,
        novel,
        absent.len().min(7),
        inversions.min(3),
        roles,
        adjacent.min(5),
        b.len().min(10),
        usize::from(a.len() < b.len()),
        usize::from(bad_number),
        pair_neg,
        p_quant * 8 + h_quant,
        family,
        ratio * 4 + pair_neg,
        ratio * 8 + novel,
        novel * 4 + pair_neg,
        16 * e.fields[0] + e.fields[1],
        e.fields[6] * 8 + e.fields[7],
        super::super::operator(&p) as usize * 16 + super::super::operator(&h) as usize,
        e.fields[3],
        e.fields[4] * 16 + e.fields[5],
        ratio * 4 + inversions.min(3),
        2 * usize::from(event(&p).is_some()) + usize::from(event(&h).is_some()),
        2 * usize::from(a.first() == b.first()) + usize::from(a.last() == b.last()),
    ];
    for (k, v) in fields.into_iter().enumerate() {
        features.push((WIDTH + 256 * k + v) as u32);
    }
    features.sort_unstable();
    features.dedup();
    Evidence {
        introduced: novel != 0,
        features,
        family,
        direct,
        fold,
    }
}
pub(crate) const DIM: usize = WIDTH + 24 * 256;

#[cfg(test)]
mod tests {
    use super::*;
    fn compare(p: &str, h: &str) -> Option<u8> {
        directed(&tokens(p), &tokens(h))
    }
    #[test]
    fn distinguishes_reversal_passive_and_negation() {
        let p = "The crane moved the trailer.";
        assert_eq!(compare(p, "The trailer was moved by the crane."), Some(0));
        assert_eq!(compare(p, "The trailer moved the crane."), Some(1));
        assert_eq!(
            compare(
                "Le moteur actionne la pompe",
                "La pompe est actionnée par le moteur"
            ),
            Some(0)
        );
        assert_eq!(
            compare(
                "Le palan soulève la charge",
                "Le palan ne soulève pas la charge"
            ),
            Some(2)
        );
        assert_eq!(
            compare(
                "The worker near the pump checked the valve",
                "The pump checked the valve"
            ),
            Some(1)
        );
    }
    #[test]
    fn abstains_on_unsupported_scopes_and_symmetry() {
        for p in [
            "If the arm grips the coil",
            "The arm and the hook grip the coil",
            "The arm may grip the coil",
            "The arm that grips the rod moves the coil",
        ] {
            assert_eq!(compare(p, "The coil grips the arm"), None);
        }
        assert_eq!(
            compare("The painter met the manager", "The manager met the painter"),
            None
        );
        assert_eq!(
            compare(
                "The crane moved the load",
                "The crane moved the load near the wall"
            ),
            None
        );
    }
}
