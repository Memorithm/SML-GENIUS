//! Opt-in reader preflight. No change to either reference image or the
//! learned judge. Decisions below need explicit facts, never gold labels.
use super::{
    inference::Verdict,
    memory::Memory,
    reason::{Answer, BUDGET},
    text::{self, Token},
};

fn words(s: &str) -> Vec<String> {
    text::tokenize(s).into_iter().map(|t| t.lower).collect()
}
fn singular(w: &str) -> &str {
    w.strip_suffix('s').filter(|v| v.len() > 2).unwrap_or(w)
}

/// One universal restriction plus an assertion of membership in that same
/// container. No existential inference from the universal alone. Only parse
/// the complete construction, so qualifications or additional sentences
/// never silently become premises.
pub(super) fn universal(premise: &str, hypothesis: &str) -> Option<Verdict> {
    let first = premise.split_whitespace().next()?;
    if !matches!(
        first.to_lowercase().as_str(),
        "tous" | "toutes" | "chaque" | "every" | "all"
    ) {
        return None;
    }
    let spans = text::sentences(premise);
    let &[(i, j), (k, l)] = spans.as_slice() else {
        return None;
    };
    if premise.contains(['?', ';', ':']) || hypothesis.contains(['?', ';', ':']) {
        return None;
    }
    let a = words(&premise[i..j]);
    let b = words(&premise[k..l]);
    let h = words(hypothesis);
    fn refs(v: &[String]) -> Vec<&str> {
        v.iter().map(String::as_str).collect()
    }
    let (a, b, h) = (refs(&a), refs(&b), refs(&h));
    let (noun, container, property, fr) = match a.as_slice() {
        ["tous" | "toutes", "les", n, "dans", "le" | "la", c, "de", _owner, "sont", v]
        | ["chaque", n, "dans", "le" | "la", c, "de", _owner, "est", v] => (*n, *c, *v, true),
        ["every", n, "in", _owner, "s", c, "is", v] => (*n, *c, *v, false),
        ["all", n, "in", _owner, "s", c, "are", v] => (*n, *c, *v, false),
        _ => return None,
    };
    let (kind, id, place) = match (fr, b.as_slice()) {
        (
            true,
            ["un" | "une", n, "appelé" | "appelée" | "nommé" | "nommée", id, "est", "dans", "ce" | "cette" | "cet", c],
        ) => (*n, *id, *c),
        (false, ["a" | "an", n, "called" | "named", id, "is", "in", "that" | "this", c]) => {
            (*n, *id, *c)
        }
        _ => return None,
    };
    let (entity, who, pred, negated) = match (fr, h.as_slice()) {
        (true, ["le" | "la", n, "appelé" | "appelée" | "nommé" | "nommée", id, "est", v]) => {
            (*n, *id, *v, false)
        }
        (
            true,
            ["le" | "la", n, "appelé" | "appelée" | "nommé" | "nommée", id, "n", "est", "pas", v],
        ) => (*n, *id, *v, true),
        (false, ["the", n, "called" | "named", id, "is", v]) => (*n, *id, *v, false),
        (false, ["the", n, "called" | "named", id, "is", "not", v]) => (*n, *id, *v, true),
        _ => return None,
    };
    Some(
        if (noun != kind && singular(noun) != kind)
            || kind != entity
            || place != container
            || who != id
            || (pred != property && (!fr || singular(property) != pred))
        {
            Verdict::Open
        } else if negated {
            Verdict::Contradicts
        } else {
            Verdict::Follows
        },
    )
}

fn decl<'t>(t: &'t [Token], head: &[&str], tail: &[&str]) -> Option<&'t [Token]> {
    if !t
        .iter()
        .map(|x| x.lower.as_str())
        .take(head.len())
        .eq(head.iter().copied())
    {
        return None;
    }
    let rest = t.get(head.len()..)?;
    let cut = rest.len().checked_sub(tail.len())?;
    if cut == 0
        || !rest[cut..]
            .iter()
            .map(|x| x.lower.as_str())
            .eq(tail.iter().copied())
    {
        return None;
    }
    Some(&rest[..cut])
}

/// A first-person preference must have a subject and an explicit value.
/// Keep the latest dated correction, refuse ambiguous or conflicting ties.
/// Never convert a request for recommendations to a personal fact.
pub(super) fn preference(m: &Memory<'_>, q: &str, now: Option<i32>) -> Option<Option<Answer>> {
    if !q.to_lowercase().contains("favor")
        && !q.to_lowercase().contains("préf")
        && !q.to_lowercase().contains("prefer")
    {
        return None;
    }
    let ask = text::tokenize(q);
    let fr = text::french(q);
    let topic = if fr {
        decl(&ask, &["quel", "est", "mon"], &["préféré"])
            .or_else(|| decl(&ask, &["quelle", "est", "ma"], &["préférée"]))
    } else {
        decl(&ask, &["what", "is", "my", "favorite"], &[])
            .or_else(|| decl(&ask, &["what", "is", "my", "preferred"], &[]))
            .or_else(|| decl(&ask, &["what", "is", "my", "favourite"], &[]))
    }?;
    if topic.len() > 5 {
        return None;
    }
    // Ambiguity belongs to one date. Undated evidence cannot erase a
    // dated correction, nor be silently treated as an older statement.
    struct Claim<'s> {
        day: Option<i32>,
        index: usize,
        value: Option<&'s str>,
    }
    let mut dated: Option<Claim<'_>> = None;
    let mut undated: Option<Claim<'_>> = None;
    for (i, s) in m.statements.iter().enumerate() {
        if (now.is_some() && s.day.is_none())
            || !s.user
            || s.question
            || s.intention
            || matches!((s.day,now),(Some(d),Some(n)) if d>n)
        {
            continue;
        }
        let tokens = text::tokenize(&s.text);
        let mut t = tokens.as_slice();
        if t.first().is_some_and(|x| x.lower == "correction") {
            t = &t[1..];
        }
        let mut v = t.iter().map(|x| x.lower.as_str());
        let offset = if fr && matches!(v.next(), Some("ma" | "mon")) {
            1
        } else if !fr
            && t.first().is_some_and(|w| w.lower == "my")
            && matches!(
                t.get(1).map(|w| w.lower.as_str()),
                Some("favorite" | "favourite" | "preferred")
            )
        {
            2
        } else {
            continue;
        };
        if !t
            .iter()
            .skip(offset)
            .take(topic.len())
            .map(|x| &x.lower)
            .eq(topic.iter().map(|x| &x.lower))
        {
            continue;
        }
        let mut end = offset + topic.len();
        if fr
            && matches!(
                t.get(end).map(|w| w.lower.as_str()),
                Some("préféré" | "préférée")
            )
        {
            end += 1
        } else if fr {
            continue;
        }
        if t.get(end).map(|x| x.lower.as_str()) != Some(if fr { "est" } else { "is" }) {
            continue;
        }
        let value = &t[end + 1..];
        let slot = if s.day.is_some() {
            &mut dated
        } else {
            &mut undated
        };
        if slot.as_ref().is_some_and(|prev| prev.day > s.day) {
            continue;
        }
        let ambiguous = value.is_empty()
            || value.len() > 6
            || value.iter().any(|w| {
                matches!(
                    w.lower.as_str(),
                    "or" | "ou"
                        | "not"
                        | "pas"
                        | "maybe"
                        | "if"
                        | "si"
                        | "perhaps"
                        | "probably"
                        | "sûrement"
                        | "peut"
                )
            });
        let literal = (!ambiguous).then(|| &s.text[value[0].lo..value[value.len() - 1].hi]);
        if let Some(prev) = slot.as_mut().filter(|prev| prev.day == s.day) {
            if literal != prev.value {
                prev.value = None;
            }
        } else {
            *slot = Some(Claim {
                day: s.day,
                index: i,
                value: literal,
            });
        }
    }
    if let (Some(a), Some(b)) = (&dated, &undated) {
        if a.value != b.value {
            return Some(None);
        }
    }
    let Some(Claim {
        index: i,
        value: Some(value),
        ..
    }) = dated.or(undated)
    else {
        return Some(None);
    };
    Some((m.statements[i].text.len() <= BUDGET).then_some(Answer {
        text: value.to_owned(),
        evidence: vec![i],
        operator: "preference",
    }))
}

/// Recognize only a directly named device. Unmentioned equipment must not
/// inherit delivery dates from another unit of the same kind.
fn named_device(t: &[Token]) -> Option<(&str, &str)> {
    let mut hits = t.windows(2).filter(|pair| {
        matches!(
            pair[0].lower.as_str(),
            "machine"
                | "pump"
                | "pompe"
                | "motor"
                | "moteur"
                | "valve"
                | "vanne"
                | "filter"
                | "filtre"
                | "turbine"
                | "sensor"
                | "capteur"
                | "press"
                | "presse"
                | "compressor"
                | "compresseur"
                | "boiler"
                | "chaudière"
                | "robot"
                | "drone"
        ) && (pair[1].capital || pair[1].lower.chars().any(|c| c.is_ascii_digit()))
    });
    let one = hits.next()?;
    hits.next()
        .is_none()
        .then_some((&one[0].lower, &one[1].lower))
}

pub(super) fn verify(
    m: &Memory<'_>,
    q: &str,
    now: Option<i32>,
    proposed: &mut Option<Answer>,
) -> bool {
    let t = text::tokenize(q);
    if let Some((kind, code)) = named_device(&t) {
        let matches = |i: usize| {
            let s = &m.statements[i];
            !s.question
                && !s.intention
                && !matches!((s.day,now),(Some(d),Some(n)) if d>n)
                && text::tokenize(&s.text)
                    .windows(2)
                    .any(|p| p[0].lower == kind && p[1].lower == code)
        };
        match proposed {
            None if !(0..m.statements.len()).any(matches) => return false,
            Some(a) if !a.evidence.iter().copied().any(matches) => return false,
            _ => {}
        }
    }
    let Some(a) = proposed else { return true };
    if a.evidence.is_empty()
        || a.evidence
            .iter()
            .any(|&i| matches!((m.statements[i].day,now),(Some(d),Some(n)) if d>n))
    {
        return false;
    }
    // An attributed relationship or a quoted entity has to occur in the
    // cited turn, not somewhere in a long, unrelated conversation.
    let supported = |name: &str| {
        a.evidence.iter().any(|&i| {
            m.turn(i)
                .any(|j| m.statements[j].tokens.iter().any(|x| x.lower == name))
        })
    };
    for w in t.windows(3) {
        if w[0].lower == "my" && w[2].lower == "s" && !supported(&w[1].lower) {
            return false;
        }
    }
    for w in &t {
        if w.lo > 0
            && w.capital
            && q[..w.lo].ends_with(['\'', '"', '«'])
            && q[w.hi..].starts_with(['\'', '"', '»'])
            && !supported(&w.lower)
        {
            return false;
        }
    }
    scoped(m, &t, a) && literal_range(m, &t, a)
}

/// A time restriction, named party or contrast is part of the question.
/// Check the cited sentences themselves. A mention in a different turn
/// does not make an unrelated number a measurement of this event.
fn scoped(m: &Memory<'_>, t: &[Token], a: &Answer) -> bool {
    let cited = |term: &Token| {
        a.evidence
            .iter()
            .any(|&i| m.statements[i].tokens.iter().any(|w| w.lemma == term.lemma))
    };
    let has = |word: &str| t.iter().any(|w| w.lower == word);
    if a.operator == "count" {
        for p in t.windows(2) {
            if !matches!(p[0].lower.as_str(), "in" | "during" | "en" | "pendant") {
                continue;
            }
            if let Some(month) = super::calendar::month(&p[1].lower) {
                for &i in &a.evidence {
                    let s = &m.statements[i];
                    let mut explicit = s
                        .tokens
                        .iter()
                        .filter_map(|w| super::calendar::month(&w.lower))
                        .peekable();
                    if explicit.peek().is_some() {
                        if !explicit.any(|day| day == month) {
                            return false;
                        }
                    } else if s.day.is_none_or(|d| super::calendar::civil(d).1 != month) {
                        return false;
                    }
                }
            }
        }
    }
    // A quoted price for only one side cannot justify savings.
    if (has("instead") && has("of") || has("plutôt") && has("que"))
        && a.operator == "value"
        && a.evidence.len() == 1
    {
        let s = &m.statements[a.evidence[0]];
        if !s.tokens.iter().any(|w| {
            matches!(
                w.lemma.as_str(),
                "save" | "saving" | "économiser" | "économie" | "difference" | "différence"
            )
        }) {
            return false;
        }
    }
    for p in t.windows(2) {
        if matches!(p[0].lower.as_str(), "my" | "mon" | "ma")
            && matches!(
                p[1].lower.as_str(),
                "dad"
                    | "father"
                    | "mom"
                    | "mother"
                    | "père"
                    | "mère"
                    | "sister"
                    | "brother"
                    | "frère"
                    | "sœur"
            )
            && !cited(&p[1])
        {
            return false;
        }
        // A modifier may distinguish two completely different activities.
        if a.operator == "habit"
            && matches!(p[0].lower.as_str(), "play" | "playing" | "jouer")
            && !matches!(p[1].lower.as_str(), "the" | "a" | "à" | "au" | "aux")
            && !cited(&p[1])
        {
            return false;
        }
    }
    if a.operator == "duration" {
        if let [.., aux, verb, modifier, noun] = t {
            if aux.lower == "been"
                && verb.lower.ends_with("ing")
                && !matches!(
                    modifier.lower.as_str(),
                    "in" | "at" | "with" | "since" | "for" | "on" | "to"
                )
                && !cited(noun)
            {
                return false;
            }
        }
    }
    true
}

/// Never turn a range into its upper endpoint. The literal is recoverable
/// for a directly asked quantity. A rate is not a remaining balance.
fn literal_range(m: &Memory<'_>, t: &[Token], a: &mut Answer) -> bool {
    let ("value", [i]) = (a.operator, a.evidence.as_slice()) else {
        return true;
    };
    let s = &m.statements[*i];
    for run in s.tokens.windows(3) {
        if !matches!(&s.text[run[0].hi..run[1].lo], "-" | "–") {
            continue;
        }
        let (Ok(lo), Ok(hi)) = (run[0].lower.parse::<u32>(), run[1].lower.parse::<u32>()) else {
            continue;
        };
        if lo >= hi || a.text.split_whitespace().next() != Some(run[1].lower.as_str()) {
            continue;
        }
        if t.iter().any(|w| {
            matches!(
                w.lower.as_str(),
                "left" | "remaining" | "reste" | "restant" | "restent"
            )
        }) {
            return false;
        }
        let Some(unit) = super::quantity::unit(&run[2].lower) else {
            continue;
        };
        if unit.duration()
            && t.iter()
                .any(|w| super::quantity::unit(&w.lower) == Some(unit))
        {
            a.text = s.text[run[0].lo..run[2].hi].to_owned();
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::super::calendar;
    use super::*;

    #[test]
    fn universal_scope_and_contradiction() {
        let p = "Toutes les billes dans la boîte de Nina sont rouges. Une bille nommée Vespa est dans cette boîte.";
        let h = "La bille nommée Vespa est rouge.";
        assert_eq!(universal(p, h), Some(Verdict::Follows));
        assert_eq!(
            universal(p, &h.replace("est", "n'est pas")),
            Some(Verdict::Contradicts)
        );
        for other in [
            p.replace("cette boîte", "cette caisse"),
            p.replace("Vespa", "Delta"),
            p.replace("Une bille", "Une gomme"),
        ] {
            assert_eq!(universal(&other, h), Some(Verdict::Open));
        }
        assert_eq!(universal(&p.replace("Toutes les", "Certaines"), h), None);
        assert_eq!(
            universal(&format!("{p} Elle a changé de couleur."), h),
            None
        );
        assert_eq!(
            universal(
                "Every pencil in Mei's bag is green. A pencil called Lua is in that bag.",
                "The pencil called Lua is not green."
            ),
            Some(Verdict::Contradicts)
        );
    }

    #[test]
    fn preference_needs_the_right_author_time_and_topic() {
        let mut m = Memory::new(None);
        let q = "What is my favorite drink?";
        m.append(1, "2026/01/01 assistant My favorite drink is tea.");
        m.append(2, "2026/02/01 user My favorite sport is curling.");
        assert!(preference(&m, q, None).unwrap().is_none());
        m.append(3, "2026/03/01 user My favorite drink is water.");
        m.append(
            4,
            "2026/04/01 user Correction: my favorite drink is coffee.",
        );
        let older = preference(&m, q, calendar::header("2026-03-20"))
            .unwrap()
            .unwrap();
        assert_eq!((older.text.as_str(), older.evidence), ("water", vec![2]));
        assert_eq!(preference(&m, q, None).unwrap().unwrap().text, "coffee");
        m.append(5, "2026-04-01 user My favorite drink is juice.");
        assert!(preference(&m, q, None).unwrap().is_none());
        assert!(preference(&m, "Can you recommend a drink?", None).is_none());
        m.append(6, "2026-05-01 user Ma couleur préférée est le vert.");
        assert_eq!(
            preference(&m, "Quelle est ma couleur préférée ?", None)
                .unwrap()
                .unwrap()
                .text,
            "le vert"
        );
    }

    #[test]
    fn only_a_strictly_newer_preference_can_clear_ambiguity() {
        let q = "What is my favorite drink?";
        let old = "2026/01/01 user My favorite drink is tea or water.";
        let new = "2026/02/01 user Correction: my favorite drink is coffee.";
        for order in [[old, new], [new, old]] {
            let mut m = Memory::new(None);
            for (i, record) in order.iter().enumerate() {
                m.append(i as u64, record);
            }
            let answer = preference(&m, q, None).unwrap().unwrap();
            assert_eq!(answer.text, "coffee");
            assert!(m.statements[answer.evidence[0]].text.ends_with("coffee."));
            assert!(preference(&m, q, calendar::header("2026-01-15"))
                .unwrap()
                .is_none());
            m.append(3, "2026/02/01 user My favorite drink is juice or tea.");
            assert!(preference(&m, q, None).unwrap().is_none());
            m.append(4, "2026/03/01 user My favorite drink is water.");
            assert_eq!(preference(&m, q, None).unwrap().unwrap().text, "water");
            m.append(5, "My favorite drink is tea.");
            assert!(preference(&m, q, None).unwrap().is_none());
        }
    }

    #[test]
    fn bounded_evidence_is_not_an_exact_endpoint_or_a_balance() {
        let mut m = Memory::new(None);
        m.append(1, "2026/01/01 user I painted for 8-11 hours.");
        m.append(2, "2026/01/02 user I read 2-4 pages per day.");
        let mut time = Some(Answer {
            text: "11 hours".into(),
            evidence: vec![0],
            operator: "value",
        });
        assert!(verify(&m, "How many hours did I paint?", None, &mut time));
        assert_eq!(time.unwrap().text, "8-11 hours");
        let mut pages = Some(Answer {
            text: "4".into(),
            evidence: vec![1],
            operator: "value",
        });
        assert!(!verify(
            &m,
            "How many pages do I have left?",
            None,
            &mut pages
        ));
    }

    #[test]
    fn reject_disjoint_time_and_topic() {
        let mut m = Memory::new(None);
        m.append(1, "2026/01/01 user I visited an island in January.");
        let mut count = Some(Answer {
            text: "1".into(),
            evidence: vec![0],
            operator: "count",
        });
        assert!(!verify(
            &m,
            "How many islands did I visit in May?",
            None,
            &mut count
        ));
        assert!(verify(
            &m,
            "How many islands did I visit in January?",
            None,
            &mut count
        ));
        m.append(
            2,
            "2026/01/02 user I have been studying classical texts for 2 years.",
        );
        let mut years = Some(Answer {
            text: "2 years".into(),
            evidence: vec![1],
            operator: "duration",
        });
        assert!(!verify(
            &m,
            "How long have I been studying classical music?",
            None,
            &mut years
        ));
    }

    #[test]
    fn unrelated_unit_cannot_justify_a_reply() {
        let mut m = Memory::new(None);
        m.append(1, "2024/03/12 user I received pump ZX1.");
        let mut answer = Some(Answer {
            text: "March 12".into(),
            evidence: vec![0],
            operator: "date",
        });
        assert!(!verify(
            &m,
            "When did I receive pump ZX2?",
            None,
            &mut answer
        ));
        assert!(!verify(
            &m,
            "When did I receive pump ZX1?",
            calendar::header("2024-03-01"),
            &mut answer
        ));
        assert!(verify(
            &m,
            "When did I receive pump ZX1?",
            None,
            &mut answer
        ));
        assert!(!verify(&m, "When did I receive pump ZX2?", None, &mut None));
    }
}
