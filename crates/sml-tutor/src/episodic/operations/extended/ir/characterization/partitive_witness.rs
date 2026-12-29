//! Independent compositional grammar for explicit part/whole statements.
//! A subset predicate and its denominator are typed separately from a
//! comparison, rate or discount. This is local lexical evidence only.
use super::super::super::number::N;
use super::learned_relation::ScalarCue;
use super::learned_relation_witness::{
    AdjunctKind, LocalCertificate, PartitiveKind, Scope, SourceAdjunct,
};

#[derive(Clone, Copy, Debug)]
struct W<'a> {
    s: &'a str,
    span: [usize; 2],
}
fn span(t: &[W<'_>]) -> Option<[usize; 2]> {
    Some([t.first()?.span[0], t.last()?.span[1]])
}
fn tokenize(s: &str, base: usize) -> Option<Vec<W<'_>>> {
    if !s.is_ascii() {
        return None;
    }
    let mut pos = 0;
    let mut out = vec![];
    for w in s.split_ascii_whitespace() {
        if out.len() >= 64 {
            return None;
        }
        let lo = pos + s.get(pos..)?.find(w)?;
        pos = lo + w.len();
        if !w
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'%' | b'-' | b'\''))
        {
            return None;
        }
        out.push(W {
            s: w,
            span: [base + lo, base + pos],
        });
    }
    Some(out)
}
fn numerator(s: &str) -> Option<N> {
    Some(N::int(match s.to_ascii_lowercase().as_str() {
        "a" | "one" => 1,
        "two" => 2,
        "three" => 3,
        "four" => 4,
        "five" => 5,
        "six" => 6,
        "seven" => 7,
        "eight" => 8,
        "nine" => 9,
        "ten" => 10,
        _ => {
            if !s.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            return N::parse(s, false);
        }
    }))
}
fn denominator(s: &str) -> Option<N> {
    Some(N::int(match s.to_ascii_lowercase().as_str() {
        "half" | "halves" => 2,
        "third" | "thirds" => 3,
        "quarter" | "quarters" | "fourth" | "fourths" => 4,
        "fifth" | "fifths" => 5,
        "sixth" | "sixths" => 6,
        "seventh" | "sevenths" => 7,
        "eighth" | "eighths" => 8,
        "ninth" | "ninths" => 9,
        "tenth" | "tenths" => 10,
        _ => return None,
    }))
}
fn within_fraction(x: N) -> Option<N> {
    (x >= N::ZERO && x <= N::ONE).then_some(x)
}
fn quantifier(t: &[W<'_>]) -> Option<(N, usize)> {
    let s = t.first()?.s;
    if let Some(p) = s.strip_suffix('%') {
        return Some((within_fraction(N::parse(p, false)?.div(N::int(100))?)?, 1));
    }
    if t.get(1).is_some_and(|x| x.s == "percent") {
        return Some((within_fraction(N::parse(s, false)?.div(N::int(100))?)?, 2));
    }
    if s.contains('/') {
        return Some((within_fraction(N::parse(s, false)?)?, 1));
    }
    if let Some((a, b)) = s.split_once('-') {
        return Some((within_fraction(numerator(a)?.div(denominator(b)?)?)?, 1));
    }
    if let Some(d) = denominator(s) {
        // A standalone fraction word denotes a singular unit fraction only.
        if matches!(
            s.to_ascii_lowercase().as_str(),
            "half"
                | "quarter"
                | "third"
                | "fourth"
                | "fifth"
                | "sixth"
                | "seventh"
                | "eighth"
                | "ninth"
                | "tenth"
        ) {
            return Some((N::ONE.div(d)?, 1));
        }
    }
    let n = numerator(s)?;
    let d = denominator(t.get(1)?.s)?;
    Some((within_fraction(n.div(d)?)?, 2))
}
/// Parse the full exact source quantifier for a source-dependent program.
pub(super) fn quantifier_evidence(text: &str) -> Option<N> {
    let t = tokenize(text, 0)?;
    let (value, n) = quantifier(&t)?;
    (n == t.len()).then_some(value)
}
fn rational(n: N) -> String {
    let (a, b) = n.rational_pair();
    if b == 1 {
        a.to_string()
    } else {
        format!("{a}/{b}")
    }
}
fn property_verb(s: &str) -> bool {
    matches!(
        s,
        "are"
            | "were"
            | "is"
            | "was"
            | "have"
            | "has"
            | "had"
            | "wear"
            | "wears"
            | "own"
            | "owns"
            | "like"
            | "likes"
            | "prefer"
            | "prefers"
            | "recommend"
            | "recommends"
            | "left"
            | "leave"
            | "arrived"
            | "died"
            | "hatched"
            | "hatch"
    )
}
fn measure_verb(s: &str) -> bool {
    matches!(
        s,
        "spends"
            | "spent"
            | "saves"
            | "saved"
            | "uses"
            | "used"
            | "ate"
            | "eats"
            | "donates"
            | "donated"
            | "gives"
            | "gave"
            | "loses"
            | "lost"
    )
}
fn referential(s: &str) -> bool {
    matches!(
        s.to_ascii_lowercase().as_str(),
        "he" | "she"
            | "they"
            | "it"
            | "his"
            | "her"
            | "their"
            | "its"
            | "these"
            | "those"
            | "this"
            | "that"
            | "them"
            | "remaining"
            | "leftover"
    )
}
fn forbidden(s: &str) -> bool {
    matches!(
        s.to_ascii_lowercase().as_str(),
        "and"
            | "or"
            | "but"
            | "while"
            | "not"
            | "no"
            | "neither"
            | "except"
            | "unless"
            | "if"
            | "when"
            | "than"
            | "as"
            | "more"
            | "less"
            | "fewer"
            | "times"
            | "percent"
            | "may"
            | "might"
            | "must"
            | "can"
            | "could"
            | "should"
            | "would"
            | "before"
            | "after"
            | "ago"
            | "later"
            | "today"
            | "yesterday"
            | "tomorrow"
            | "next"
            | "last"
            | "now"
            | "already"
            | "only"
            | "other"
            | "different"
            | "another"
    )
}
fn nominal(t: &[W<'_>]) -> Option<([usize; 2], bool)> {
    // Preserve all explicit group restrictions. No dropped coordination or
    // quantity-changing modifiers. An exact source pronoun is not a resolved ID.
    let skip = usize::from(
        t.first()
            .is_some_and(|w| matches!(w.s.to_ascii_lowercase().as_str(), "the" | "a" | "an")),
    );
    let t = t.get(skip..)?;
    if t.is_empty() || t.len() > 8 {
        return None;
    }
    if t.iter().any(|w| {
        forbidden(w.s)
            || property_verb(w.s)
            || measure_verb(w.s)
            || !w
                .s
                .bytes()
                .all(|b| b.is_ascii_alphabetic() || b == b'\'' || b == b'-')
    }) {
        return None;
    }
    if t.last().is_some_and(|w| {
        matches!(
            w.s,
            "of" | "in" | "on" | "at" | "from" | "for" | "to" | "with"
        )
    }) {
        return None;
    }
    if t.len() == 1 && referential(t[0].s) {
        return None;
    }
    Some((span(t)?, t.iter().any(|w| referential(w.s))))
}
fn property(t: &[W<'_>]) -> Option<([usize; 2], bool)> {
    let v = t.first()?;
    if !property_verb(v.s) {
        return None;
    }
    if matches!(
        v.s,
        "left" | "leave" | "arrived" | "died" | "hatched" | "hatch"
    ) {
        return (t.len() == 1).then_some((v.span, false));
    }
    let (p, context) = nominal(&t[1..])?;
    let evidence = if matches!(v.s, "are" | "were" | "is" | "was") {
        p
    } else {
        span(t)?
    };
    Some((evidence, context))
}
fn subset(
    clause: [usize; 2],
    group: ([usize; 2], bool),
    pred: ([usize; 2], bool),
    coefficient: ScalarCue,
    scope: Scope,
) -> LocalCertificate {
    LocalCertificate {
        clause,
        lhs: pred.0,
        rhs: group.0,
        item: group.0,
        action: "subset_property",
        scope,
        factor: Some(coefficient),
        offset: None,
        partitive: Some(PartitiveKind::SubsetCount),
        context_required: group.1 || pred.1,
        adjuncts: vec![],
        admissible: false,
    }
}
fn cue(t: &[W<'_>], n: N) -> Option<ScalarCue> {
    Some(ScalarCue {
        evidence: span(t)?,
        value: rational(n),
    })
}
fn forward(t: &[W<'_>], scope: Scope) -> Option<LocalCertificate> {
    let (n, k) = quantifier(t)?;
    if t.get(k)?.s != "of" {
        return None;
    }
    let rest = t.get(k + 1..)?;
    let mut found = None;
    for i in 1..rest.len() {
        if let (Some(g), Some(p)) = (nominal(&rest[..i]), property(&rest[i..])) {
            if found.is_some() {
                return None;
            } // distinct split, unresolved
            found = Some(subset(span(t)?, g, p, cue(&t[..k], n)?, scope));
        }
    }
    found
}
fn named_or_pronoun(s: &str) -> bool {
    let b = s.as_bytes();
    if matches!(
        s.to_ascii_lowercase().as_str(),
        "his"
            | "her"
            | "their"
            | "its"
            | "these"
            | "those"
            | "that"
            | "them"
            | "the"
            | "a"
            | "an"
            | "there"
            | "it"
            | "if"
    ) {
        return false;
    }
    (!b.is_empty() && b[0].is_ascii_uppercase() && b[1..].iter().all(u8::is_ascii_lowercase))
        || matches!(s, "he" | "she" | "they")
}
fn measure(t: &[W<'_>], scope: Scope) -> Option<LocalCertificate> {
    let [actor, v, rest @ ..] = t else {
        return None;
    };
    if !named_or_pronoun(actor.s)
        || !measure_verb(v.s)
        || matches!(actor.s, "The" | "A" | "An" | "There" | "It" | "If")
    {
        return None;
    }
    let (n, k) = quantifier(rest)?;
    if rest.get(k)?.s != "of" {
        return None;
    }
    let denom = rest.get(k + 1..)?;
    // Preserve the original denominator/attachment boundary. An attachment
    // could modify the event OR the denominator, so never certify it as a
    // locally verified relation. Keep the unresolved phrase for closure.
    let attach = |w: &W<'_>| {
        matches!(
            w.s,
            "to" | "for"
                | "with"
                | "on"
                | "at"
                | "in"
                | "toward"
                | "towards"
                | "into"
                | "by"
                | "from"
        )
    };
    let (g, adjuncts) = if let Some(i) = denom.iter().position(attach) {
        // "going to" is one unresolved event attachment, not part of a
        // nominal denominator. Retain the whole phrase including the gerund.
        let start = if denom[i].s == "to"
            && i > 0
            && matches!(denom[i - 1].s, "going" | "traveling" | "travelling")
        {
            i - 1
        } else {
            i
        };
        let g = nominal(&denom[..start])?;
        let tail = denom.get(i + 1..)?;
        if tail.iter().any(attach) || nominal(tail).is_none() {
            return None;
        }
        (
            g,
            vec![SourceAdjunct {
                kind: AdjunctKind::UnresolvedAttachment,
                evidence: span(&denom[start..])?,
            }],
        )
    } else {
        (nominal(denom)?, vec![])
    };
    Some(LocalCertificate {
        clause: span(t)?,
        lhs: span(&t[..2])?,
        rhs: g.0,
        item: g.0,
        action: "measure_portion",
        scope,
        factor: cue(&rest[..k], n),
        offset: None,
        partitive: Some(PartitiveKind::MeasurePortion),
        context_required: g.1 || referential(actor.s) || !adjuncts.is_empty(),
        adjuncts,
        admissible: false,
    })
}
pub(super) fn parse(text: &str, base: usize, scope: Scope) -> Option<LocalCertificate> {
    // Of-group, quantifier predicate: explicit comma, no dropping conditions.
    if let Some(group_text) = text
        .strip_prefix("Of ")
        .or_else(|| text.strip_prefix("of "))
    {
        let (g, p) = group_text.split_once(", ")?;
        if p.contains(',') {
            return None;
        }
        let group_tokens = tokenize(g, base + 3)?;
        let t = tokenize(p, base + 3 + g.len() + 2)?;
        let (n, k) = quantifier(&t)?;
        let pred = property(&t[k..])?;
        return Some(subset(
            [base, base + text.len()],
            nominal(&group_tokens)?,
            pred,
            cue(&t[..k], n)?,
            scope,
        ));
    }
    let t = tokenize(text, base)?;
    forward(&t, scope).or_else(|| measure(&t, scope))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_subset_and_inverted_are_same_algebra_not_same_source() {
        let a = "40 percent of the students have glasses";
        let b = "Of the students, 40% have glasses";
        let x = parse(a, 0, Scope::AssertedLocal).unwrap();
        let y = parse(b, 0, Scope::AssertedLocal).unwrap();
        assert_eq!(x.factor.as_ref().unwrap().value, "2/5");
        assert_eq!(y.factor.as_ref().unwrap().value, "2/5");
        assert_eq!(&a[x.lhs[0]..x.lhs[1]], "have glasses");
        assert_eq!(&b[y.rhs[0]..y.rhs[1]], "students");
        assert_ne!(x.factor.unwrap().evidence, y.factor.unwrap().evidence);
        assert_eq!(x.partitive, Some(PartitiveKind::SubsetCount));
        assert!(!x.admissible);
    }
    #[test]
    fn compound_fraction_and_context() {
        let x = parse(
            "Robby saves two-fifths of his salary",
            0,
            Scope::AssertedLocal,
        )
        .unwrap();
        assert_eq!(x.factor.unwrap().value, "2/5");
        assert_eq!(x.partitive, Some(PartitiveKind::MeasurePortion));
        assert!(x.context_required);
        let y = parse(
            "Three-fourths of the visitors are residents of New York City",
            0,
            Scope::AssertedLocal,
        )
        .unwrap();
        assert_eq!(y.factor.unwrap().value, "3/4");
        assert!(!y.context_required);
    }
    #[test]
    fn reject_discount_chance_conjunction_and_impossible_subset() {
        for t in [
            "Ada gets a 10% discount",
            "There is a 30% chance of rain",
            "120% of students have glasses",
            "Half of students and teachers have glasses",
            "Half of students have glasses but not today",
            "Ada spends half of that",
            "20% more apples than Bea",
        ] {
            assert!(parse(t, 0, Scope::AssertedLocal).is_none(), "{t}");
        }
    }
    #[test]
    fn unresolved_attachments_are_retained_not_certified() {
        for (t, den, suffix) in [
            ("Ada gave half of the apples to Bea", "apples", "to Bea"),
            (
                "Ada spends 20% of her income on rent",
                "her income",
                "on rent",
            ),
            (
                "Ada uses a third of her pages for art",
                "her pages",
                "for art",
            ),
        ] {
            let c = parse(t, 0, Scope::AssertedLocal).unwrap();
            assert!(c.context_required && !c.admissible);
            assert_eq!(&t[c.rhs[0]..c.rhs[1]], den);
            assert_eq!(c.adjuncts.len(), 1);
            let e = c.adjuncts[0].evidence;
            assert_eq!(&t[e[0]..e[1]], suffix);
        }
        assert!(parse(
            "Ada spends half of her income on rent for Bea",
            0,
            Scope::AssertedLocal
        )
        .is_none());
    }
    #[test]
    fn demonstrative_and_motion_purpose_never_bind_silently() {
        let c = parse("Half of this amount are red", 0, Scope::AssertedLocal).unwrap();
        assert!(c.context_required);
        let t = "Ada spends half of her allowance going to the cinema";
        let c = parse(t, 0, Scope::AssertedLocal).unwrap();
        assert!(c.context_required);
        assert_eq!(&t[c.rhs[0]..c.rhs[1]], "her allowance");
        let a = c.adjuncts[0].evidence;
        assert_eq!(&t[a[0]..a[1]], "going to the cinema");
    }
}
