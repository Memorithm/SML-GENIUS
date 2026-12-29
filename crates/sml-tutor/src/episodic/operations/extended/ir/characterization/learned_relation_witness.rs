//! Independent, closed-fragment *local* Witness for learned affine proposals.
//! This reader never sees scores, learned span features, answer labels, or the
//! proposal parser. A local certificate is not a full-document interpretation.
use super::super::super::number::N;
use super::learned_relation::{RelationProposal, ScalarCue};
use serde::Serialize;
use sml_core::tutor::hash::Digest;

#[path = "local_affine_closure.rs"]
pub mod closure;

#[path = "local_fact_witness.rs"]
pub mod facts;
#[path = "subset_closure.rs"]
pub mod subset;
#[path = "local_transfer_witness.rs"]
pub mod transfers;

const MAX_TEXT: usize = 16_384;
const MAX_CLAUSES: usize = 128;
const MAX_WORDS: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    AssertedLocal,
    ConditionalPremise,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PartitiveKind {
    SubsetCount,
    MeasurePortion,
}
fn false_value(x: &bool) -> bool {
    !*x
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AdjunctKind {
    Frame,
    UnresolvedAttachment,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SourceAdjunct {
    pub kind: AdjunctKind,
    pub evidence: [usize; 2],
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct LocalCertificate {
    pub clause: [usize; 2],
    pub lhs: [usize; 2],
    pub rhs: [usize; 2],
    pub item: [usize; 2],
    pub action: &'static str,
    pub scope: Scope,
    pub factor: Option<ScalarCue>,
    pub offset: Option<ScalarCue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub partitive: Option<PartitiveKind>,
    #[serde(skip_serializing_if = "false_value")]
    pub context_required: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub adjuncts: Vec<SourceAdjunct>,
    pub admissible: bool,
}
#[derive(Debug, Serialize)]
pub struct LocalRead {
    source_sha256: String,
    question: bool,
    certificates: Vec<LocalCertificate>,
    unread_clauses: usize,
    budget_exhausted: bool,
    admissible: bool,
}
impl LocalRead {
    pub fn certificates(&self) -> &[LocalCertificate] {
        &self.certificates
    }
    pub fn budget_exhausted(&self) -> bool {
        self.budget_exhausted
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalVerdict {
    VerifiedLocal,
    ConflictingLocal,
    ContextRequired,
    Unknown,
    BudgetExhausted,
}
#[derive(Clone, Copy, Debug)]
struct W<'a> {
    s: &'a str,
    span: [usize; 2],
}
fn span(t: &[W<'_>]) -> Option<[usize; 2]> {
    Some([t.first()?.span[0], t.last()?.span[1]])
}
fn words(s: &str, base: usize) -> Option<Vec<W<'_>>> {
    if !s.is_ascii() {
        return None;
    }
    let mut pos = 0;
    let mut out = Vec::new();
    for w in s.split_ascii_whitespace() {
        if out.len() >= MAX_WORDS {
            return None;
        }
        let lo = pos + s.get(pos..)?.find(w)?;
        pos = lo + w.len();
        // Punctuation is not discarded inside a clause. Numbers may carry exact
        // decimal/fraction/percent notation; any other punctuation refuses.
        if !w
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'/' | b'%'))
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
fn named(w: W<'_>) -> bool {
    let b = w.s.as_bytes();
    !b.is_empty()
        && b[0].is_ascii_uppercase()
        && b[1..].iter().all(u8::is_ascii_lowercase)
        && !matches!(
            w.s,
            "I" | "If"
                | "He"
                | "She"
                | "They"
                | "It"
                | "We"
                | "You"
                | "There"
                | "Then"
                | "The"
                | "Last"
                | "Next"
                | "Before"
                | "After"
                | "Every"
                | "Each"
                | "Both"
                | "All"
                | "Some"
                | "No"
                | "Not"
                | "In"
                | "On"
                | "At"
                | "When"
                | "Today"
                | "Yesterday"
                | "Tomorrow"
        )
}
fn action(w: &str) -> Option<&'static str> {
    match w {
        "has" | "have" => Some("have_present"),
        "had" => Some("have_past"),
        "sold" => Some("sell_past"),
        "sells" | "sell" => Some("sell_present"),
        "collected" => Some("collect_past"),
        "collects" | "collect" => Some("collect_present"),
        "won" => Some("win_past"),
        "wins" => Some("win_present"),
        "bought" => Some("buy_past"),
        "buys" => Some("buy_present"),
        "caught" => Some("catch_past"),
        "catches" => Some("catch_present"),
        "planted" => Some("plant_past"),
        "plants" => Some("plant_present"),
        "earned" => Some("earn_past"),
        "earns" => Some("earn_present"),
        "contributed" => Some("contribute_past"),
        "read" => Some("read_unspecified"),
        "owns" => Some("own_present"),
        _ => None,
    }
}
fn name_prefix(t: &[W<'_>]) -> Option<([usize; 2], usize)> {
    let skip = usize::from(t.first().is_some_and(|x| matches!(x.s, "The" | "the")));
    let n = t
        .get(skip..)?
        .iter()
        .take_while(|&&w| named(w))
        .take(3)
        .count();
    if n == 0 {
        return None;
    }
    Some((span(t.get(skip..skip + n)?)?, skip + n))
}
fn name_suffix(t: &[W<'_>], act: &str) -> Option<[usize; 2]> {
    let (r, n) = name_prefix(t)?;
    match &t[n..] {
        [] => Some(r),
        [w] if action(w.s) == Some(act) => Some(r),
        [w] if w.s == "did" && act.ends_with("_past") => Some(r),
        [w] if matches!(w.s, "does" | "do") && act.ends_with("_present") => Some(r),
        _ => None,
    }
}
fn quantity(w: W<'_>) -> Option<N> {
    let n = match w.s {
        "zero" => 0,
        "one" => 1,
        "two" => 2,
        "three" => 3,
        "four" => 4,
        "five" => 5,
        "six" => 6,
        "seven" => 7,
        "eight" => 8,
        "nine" => 9,
        "ten" => 10,
        "eleven" => 11,
        "twelve" => 12,
        "thirteen" => 13,
        "fourteen" => 14,
        "fifteen" => 15,
        "sixteen" => 16,
        "seventeen" => 17,
        "eighteen" => 18,
        "nineteen" => 19,
        "twenty" => 20,
        _ => {
            if !w.s.as_bytes().first()?.is_ascii_digit()
                || !w
                    .s
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'/'))
            {
                return None;
            }
            let x = N::parse(w.s, false)?;
            return (x >= N::ZERO).then_some(x);
        }
    };
    Some(N::int(n))
}
fn rational(n: N) -> String {
    let (a, b) = n.rational_pair();
    if b == 1 {
        a.to_string()
    } else {
        format!("{a}/{b}")
    }
}
fn coefficient(t: &[W<'_>], n: N) -> Option<ScalarCue> {
    Some(ScalarCue {
        evidence: span(t)?,
        value: rational(n),
    })
}
fn delta_sign(s: &str) -> Option<N> {
    match s {
        "more" | "older" => Some(N::ONE),
        "less" | "fewer" | "younger" => Some(N::int(-1)),
        _ => None,
    }
}
fn ratio(t: &[W<'_>]) -> Option<(N, usize)> {
    let a = t.first()?;
    let (x, n) = match a.s {
        "twice" | "double" => (N::int(2), 1),
        "triple" => (N::int(3), 1),
        "half" => (N::new(1, 2)?, 1),
        "quarter" => (N::new(1, 4)?, 1),
        "third" => (N::new(1, 3)?, 1),
        _ => {
            if t.get(1)?.s != "times" {
                return None;
            }
            (quantity(*a)?, 2)
        }
    };
    Some((x, n))
}
fn object(t: &[W<'_>]) -> Option<[usize; 2]> {
    // Closed nominal phrase fragment. Exclude coordination, negation, time,
    // quantifiers, coreference and verbs rather than silently dropping them.
    if t.is_empty()
        || t.len() > 4
        || t.iter().any(|w| {
            !w.s.bytes().all(|b| b.is_ascii_lowercase())
                || action(w.s).is_some()
                || matches!(
                    w.s,
                    "and"
                        | "or"
                        | "not"
                        | "no"
                        | "of"
                        | "the"
                        | "a"
                        | "an"
                        | "each"
                        | "every"
                        | "all"
                        | "both"
                        | "his"
                        | "her"
                        | "their"
                        | "its"
                        | "he"
                        | "she"
                        | "they"
                        | "it"
                        | "as"
                        | "than"
                        | "more"
                        | "less"
                        | "fewer"
                        | "times"
                        | "now"
                        | "before"
                        | "after"
                        | "last"
                        | "next"
                        | "today"
                        | "yesterday"
                        | "tomorrow"
                        | "only"
                        | "since"
                        | "during"
                        | "at"
                        | "in"
                        | "on"
                        | "from"
                        | "to"
                        | "if"
                        | "when"
                        | "while"
                        | "but"
                        | "already"
                        | "remaining"
                        | "original"
                        | "current"
                        | "ago"
                )
        })
    {
        return None;
    }
    span(t)
}
#[derive(Debug)]
struct Tail {
    rhs: [usize; 2],
    item: [usize; 2],
    factor: Option<ScalarCue>,
    offset: Option<ScalarCue>,
}
fn scaled(t: &[W<'_>], act: &str) -> Option<Tail> {
    let (m, n) = ratio(t)?;
    let [as1, many, rest @ ..] = t.get(n..)? else {
        return None;
    };
    if as1.s != "as" || !matches!(many.s, "many" | "much") {
        return None;
    }
    // Exactly one split between typed item and referenced owner.
    let sep = rest.iter().position(|w| w.s == "as")?;
    let item = object(&rest[..sep])?;
    let rhs = name_suffix(&rest[sep + 1..], act)?;
    Some(Tail {
        rhs,
        item,
        factor: coefficient(&t[..n], m),
        offset: None,
    })
}
fn comparison(t: &[W<'_>], act: &str) -> Option<Tail> {
    if let Some(r) = scaled(t, act) {
        return Some(r);
    }
    let [q, sign, tail @ ..] = t else {
        return None;
    };
    if !matches!(sign.s, "more" | "less" | "fewer") {
        return None;
    }
    // Percentage relation is multiplicative, never a literal absolute delta.
    if let Some(p) = q.s.strip_suffix('%') {
        let n = N::parse(p, false)?;
        if n < N::ZERO || !p.as_bytes().first()?.is_ascii_digit() {
            return None;
        }
        let m = N::ONE.add(n.div(N::int(100))?.mul(delta_sign(sign.s)?)?)?;
        if m < N::ZERO {
            return None;
        }
        let sep = tail.iter().position(|w| w.s == "than")?;
        return Some(Tail {
            rhs: name_suffix(&tail[sep + 1..], act)?,
            item: object(&tail[..sep])?,
            factor: coefficient(&t[..2], m),
            offset: None,
        });
    }
    let d = quantity(*q)?.mul(delta_sign(sign.s)?)?;
    if tail.first()?.s == "than" {
        let mut tr = scaled(&tail[1..], act)?;
        tr.offset = coefficient(&t[..2], d);
        return Some(tr);
    }
    let sep = tail.iter().position(|w| w.s == "than")?;
    Some(Tail {
        rhs: name_suffix(&tail[sep + 1..], act)?,
        item: object(&tail[..sep])?,
        factor: None,
        offset: coefficient(&t[..2], d),
    })
}
fn age(t: &[W<'_>]) -> Option<Tail> {
    // Explicit age comparison establishes the dimension; no inference from
    // "times younger", which is intentionally ambiguous.
    if let Some((m, n)) = ratio(t) {
        let [a, old, b, rest @ ..] = t.get(n..)? else {
            return None;
        };
        if a.s == "as" && old.s == "old" && b.s == "as" {
            return Some(Tail {
                rhs: name_suffix(rest, "age_local")?,
                item: old.span,
                factor: coefficient(&t[..n], m),
                offset: None,
            });
        }
    }
    let [n, unit, sign, than, rest @ ..] = t else {
        return None;
    };
    if unit.s != "years" || !matches!(sign.s, "older" | "younger") || than.s != "than" {
        return None;
    }
    Some(Tail {
        rhs: name_suffix(rest, "age_local")?,
        item: unit.span,
        factor: None,
        offset: coefficient(&t[..3], quantity(*n)?.mul(delta_sign(sign.s)?)?),
    })
}
fn closed(t: &[W<'_>], scope: Scope) -> Option<LocalCertificate> {
    let (lhs, n) = name_prefix(t)?;
    let v = t.get(n)?;
    let (action, tail) = if v.s == "is" {
        ("age_local", age(t.get(n + 1..)?)?)
    } else {
        let a = action(v.s)?;
        (a, comparison(t.get(n + 1..)?, a)?)
    };
    let name_tokens = |s: [usize; 2]| {
        t.iter()
            .filter(move |w| s[0] <= w.span[0] && w.span[1] <= s[1])
            .map(|w| w.s.to_ascii_lowercase())
            .collect::<Vec<_>>()
    };
    if lhs == tail.rhs || name_tokens(lhs) == name_tokens(tail.rhs) {
        return None;
    }
    Some(LocalCertificate {
        clause: span(t)?,
        lhs,
        rhs: tail.rhs,
        item: tail.item,
        action,
        scope,
        factor: tail.factor,
        offset: tail.offset,
        partitive: None,
        context_required: false,
        adjuncts: vec![],
        admissible: false,
    })
}
/// Coordination is accepted only when every segment independently parses.
/// A list in the RHS or a dangling qualifier cannot be mistaken for a second
/// complete statement.
fn group(t: &[W<'_>], scope: Scope) -> Option<Vec<LocalCertificate>> {
    if let Some(c) = closed(t, scope) {
        return Some(vec![c]);
    }
    let mut start = 0;
    let mut out = Vec::new();
    for (i, w) in t.iter().enumerate() {
        if w.s == "and" || w.s == "while" {
            out.push(closed(&t[start..i], scope)?);
            start = i + 1;
        }
    }
    if start == 0 {
        return None;
    }
    out.push(closed(&t[start..], scope)?);
    Some(out)
}
/// Parse an entire segment before accepting a coordination. Keep the existing
/// exact closures first, then admit mixed comparison/partitive segments only
/// if *all* conjuncts independently close. A shared noun phrase is not a clause.
fn single(s: &str, base: usize, scope: Scope) -> Option<LocalCertificate> {
    words(s, base)
        .and_then(|t| closed(&t, scope))
        .or_else(|| super::partitive_witness::parse(s, base, scope))
}

fn complete_group(s: &str, base: usize, scope: Scope) -> Option<Vec<LocalCertificate>> {
    if let Some(c) = words(s, base).and_then(|t| group(&t, scope)) {
        return Some(c);
    }
    if let Some(c) = super::partitive_witness::parse(s, base, scope) {
        return Some(vec![c]);
    }
    // Only explicit bounded conjunctions; no implicit subject, disjunction,
    // ellipsis, or removal of punctuation inside a constituent.
    let mut start = 0;
    let mut out = vec![];
    for (i, _) in s.match_indices(' ') {
        let sep = [" and ", " while "]
            .into_iter()
            .find(|sep| s[i..].starts_with(sep));
        let Some(sep) = sep else { continue };
        let left = s.get(start..i)?;
        let left = left.strip_suffix(',').unwrap_or(left);
        if out.len() >= 7 {
            return None;
        }
        out.push(single(left, base + start, scope)?);
        start = i + sep.len();
    }
    if out.is_empty() {
        return None;
    }
    out.push(single(s.get(start..)?, base + start, scope)?);
    Some(out)
}

/// A source frame is not an entity or a proven binding. Preserve it,
/// keep the local equations but require a contextual witness.
fn framed_group(s: &str, base: usize, scope: Scope) -> Option<Vec<LocalCertificate>> {
    let (frame, body) = s.split_once(", ")?;
    if !frame.starts_with("In ")
        || frame.len() <= 3
        || frame.split_whitespace().count() > 12
        || !frame.bytes().all(|b| {
            b.is_ascii_alphabetic() || b.is_ascii_digit() || matches!(b, b' ' | b'-' | b'\'')
        })
    {
        return None;
    }
    // Reject embedded subordinate clauses rather than silently dropping them.
    let fw = frame.split_whitespace().skip(1);
    if fw.clone().any(|w| {
        matches!(
            w.to_ascii_lowercase().as_str(),
            "if" | "unless"
                | "when"
                | "not"
                | "or"
                | "and"
                | "while"
                | "has"
                | "have"
                | "had"
                | "is"
                | "are"
                | "was"
                | "were"
        )
    }) {
        return None;
    }
    let mut cs = complete_group(body, base + frame.len() + 2, scope)?;
    for c in &mut cs {
        c.adjuncts.push(SourceAdjunct {
            kind: AdjunctKind::Frame,
            evidence: [base, base + frame.len()],
        });
        c.context_required = true;
    }
    Some(cs)
}

fn read_sentence(s: &str, base: usize, question: bool) -> Option<Vec<LocalCertificate>> {
    let trimmed = s.trim();
    let begin = base + s.len() - s.trim_start().len();
    if question {
        let prefix = trimmed.strip_prefix("If ")?;
        // Last separator permits a fully typed coordinated premise.
        let (premise, query) = prefix.rsplit_once(", ")?;
        if query.contains(',')
            || !query.ends_with('?')
            || !query.to_ascii_lowercase().starts_with("how ")
        {
            return None;
        }
        return complete_group(premise, begin + 3, Scope::ConditionalPremise);
    }
    let body = trimmed.strip_suffix('.')?;
    complete_group(body, begin, Scope::AssertedLocal)
        .or_else(|| framed_group(body, begin, Scope::AssertedLocal))
}
pub fn read(text: &str, question: bool) -> LocalRead {
    let mut r = LocalRead {
        source_sha256: Digest::of(text.as_bytes()).to_hex(),
        question,
        certificates: vec![],
        unread_clauses: 0,
        budget_exhausted: false,
        admissible: false,
    };
    if text.len() > MAX_TEXT {
        r.budget_exhausted = true;
        return r;
    }
    let mut start = 0;
    let mut count = 0;
    for (i, c) in text.char_indices() {
        let end = i + c.len_utf8();
        if matches!(c, '?' | '!' | ';')
            || (c == '.' && text[end..].chars().next().is_none_or(char::is_whitespace))
        {
            count += 1;
            if count > MAX_CLAUSES {
                r.budget_exhausted = true;
                break;
            }
            if let Some(cs) = read_sentence(&text[start..end], start, question) {
                r.certificates.extend(cs);
            } else {
                r.unread_clauses += 1;
            }
            start = end;
        }
    }
    if !r.budget_exhausted && !text[start..].trim().is_empty() {
        r.unread_clauses += 1;
    }
    r
}
fn same_cue(a: Option<&ScalarCue>, b: Option<&ScalarCue>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            a.evidence == b.evidence
                && N::parse(&a.value, false)
                    .zip(N::parse(&b.value, false))
                    .is_some_and(|(x, y)| x == y)
        }
        _ => false,
    }
}
fn contains(outer: [usize; 2], inner: [usize; 2]) -> bool {
    outer[0] <= inner[0] && inner[0] < inner[1] && inner[1] <= outer[1]
}
/// Compare a complete local certificate to the proposed tuple. Unknown does
/// not imply negation; failed binding does not prove a contrary interpretation.
pub fn judge(read: &LocalRead, text: &str, question: bool, p: &RelationProposal) -> LocalVerdict {
    if p.admissible
        || read.question != question
        || read.source_sha256 != Digest::of(text.as_bytes()).to_hex()
    {
        return LocalVerdict::Unknown;
    }
    if read.budget_exhausted {
        return LocalVerdict::BudgetExhausted;
    }
    if p.rhs.len() != 1
        || !contains(p.region, p.lhs)
        || !contains(p.region, p.rhs[0])
        || text.get(p.region[0]..p.region[1]).is_none()
    {
        return LocalVerdict::Unknown;
    }
    let anchor = match p.anchor[0] {
        2 => p.factor.as_ref(),
        3 => p.offset.as_ref(),
        _ => None,
    };
    if anchor.is_none_or(|x| x.evidence != [p.anchor[1], p.anchor[2]]) {
        return LocalVerdict::Unknown;
    }
    let mut conflict = false;
    for c in &read.certificates {
        if !contains(p.region, c.clause) {
            continue;
        }
        if c.lhs == p.lhs && c.rhs == p.rhs[0] {
            if same_cue(c.factor.as_ref(), p.factor.as_ref())
                && same_cue(c.offset.as_ref(), p.offset.as_ref())
            {
                return if c.context_required {
                    LocalVerdict::ContextRequired
                } else {
                    LocalVerdict::VerifiedLocal
                };
            }
            conflict |= c.adjuncts.is_empty();
        } else if c.lhs == p.rhs[0] && c.rhs == p.lhs {
            conflict |= c.adjuncts.is_empty();
        }
    }
    if conflict {
        LocalVerdict::ConflictingLocal
    } else {
        LocalVerdict::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn prop(c: &LocalCertificate, region: [usize; 2]) -> RelationProposal {
        RelationProposal {
            lhs: c.lhs,
            rhs: vec![c.rhs],
            factor: c.factor.clone(),
            offset: c.offset.clone(),
            anchor: c
                .factor
                .as_ref()
                .map(|x| [2, x.evidence[0], x.evidence[1]])
                .or_else(|| c.offset.as_ref().map(|x| [3, x.evidence[0], x.evidence[1]]))
                .unwrap(),
            region,
            admissible: false,
        }
    }
    #[test]
    fn exact_affine_and_inverse_distinct() {
        let t = "Ada has 5 more than twice as many apples as Bea.";
        let r = read(t, false);
        assert_eq!(r.certificates.len(), 1);
        let p = prop(&r.certificates[0], [0, t.len()]);
        assert_eq!(judge(&r, t, false, &p), LocalVerdict::VerifiedLocal);
        let mut swap = p.clone();
        std::mem::swap(&mut swap.lhs, &mut swap.rhs[0]);
        assert_eq!(judge(&r, t, false, &swap), LocalVerdict::ConflictingLocal);
        let mut wrong = p.clone();
        wrong.offset.as_mut().unwrap().value = "-5".into();
        assert_eq!(judge(&r, t, false, &wrong), LocalVerdict::ConflictingLocal);
        assert_eq!(
            judge(&r, &t.replace("Ada", "Eva"), false, &p),
            LocalVerdict::Unknown
        );
    }
    #[test]
    fn source_specific_rational_scope() {
        let t = "If Ada has 20% more apples than Bea, how many apples does Ada have?";
        let r = read(t, true);
        assert_eq!(r.certificates.len(), 1);
        assert_eq!(r.certificates[0].scope, Scope::ConditionalPremise);
        assert_eq!(r.certificates[0].factor.as_ref().unwrap().value, "6/5");
        let p = prop(&r.certificates[0], [0, t.len()]);
        assert_eq!(judge(&r, t, true, &p), LocalVerdict::VerifiedLocal);
        assert_eq!(judge(&r, t, false, &p), LocalVerdict::Unknown);
        assert!(!r.admissible && !r.certificates[0].admissible);
    }
    #[test]
    fn reject_ambiguity_temporal_and_extra_roles() {
        for t in [
            "Ada has three times more apples than Bea.",
            "Ada has twice as many apples as Bea and Cara.",
            "Ada has 5 more apples than Bea yesterday.",
            "Ada has 5 more apples than Bea but only today.",
            "She has 5 more apples than Bea.",
            "Ada has not 5 more apples than Bea.",
            "Ada has 5 older apples than Bea.",
            "Ada has 5 more apples than Ada.",
        ] {
            assert!(read(t, false).certificates.is_empty(), "{t}");
        }
    }
    #[test]
    fn coordination_is_independent_and_budget_explicit() {
        let r = read(
            "Ada has 5 more apples than Bea and Cara has twice as many apples as Ada.",
            false,
        );
        assert_eq!(r.certificates.len(), 2);
        assert!(read(&"X. ".repeat(129), false).budget_exhausted);
    }
    #[test]
    fn mixed_coordinated_relations_preserve_distinct_sources() {
        let t = "Half of students have glasses, while Ada has 5 more apples than Bea.";
        let r = read(t, false);
        assert_eq!(r.certificates.len(), 2);
        assert_eq!(r.unread_clauses, 0);
        let a = &r.certificates[0];
        let b = &r.certificates[1];
        assert_eq!(&t[a.rhs[0]..a.rhs[1]], "students");
        assert_eq!(&t[b.rhs[0]..b.rhs[1]], "Bea");
        assert!(a.clause[1] < b.clause[0]);
        for bad in [
            "Half of students and teachers have glasses.",
            "Half of students have glasses, while Ada has apples.",
            "Half of students have glasses, or Ada has 5 more apples than Bea.",
        ] {
            assert!(read(bad, false).certificates.is_empty(), "{bad}");
        }
    }

    #[test]
    fn unresolved_frame_does_not_vanish() {
        let t = "In the morning, Ada has 5 more apples than Bea.";
        let r = read(t, false);
        assert_eq!(r.certificates.len(), 1);
        let c = &r.certificates[0];
        assert!(c.context_required && !c.admissible);
        let a = &c.adjuncts[0];
        assert_eq!(a.kind, AdjunctKind::Frame);
        assert_eq!(&t[a.evidence[0]..a.evidence[1]], "In the morning");
        assert_eq!(
            judge(&r, t, false, &prop(c, [0, t.len()])),
            LocalVerdict::ContextRequired
        );
        assert!(read(
            "In case Ada is absent, Ada has 5 more apples than Bea.",
            false
        )
        .certificates
        .is_empty());
    }
}
