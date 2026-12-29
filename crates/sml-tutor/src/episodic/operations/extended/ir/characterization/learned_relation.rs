//! Compile learned source-span proposals into ordered affine *hypotheses*.
//! Neither a lexical cue nor a learned score proves a relation. The independent
//! Witness must bind every field before any answer may be admitted.
use super::super::super::number::N;
use super::learned_span::{ByteSpan, SpanProposal};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const MAX_TEXT: usize = 16_384;
const MAX_FIELD: usize = 12;
const MAX_TRIALS: usize = 8_192;
const PER_ANCHOR: usize = 48;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RelationError {
    Source,
    Shape,
    Budget,
}
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ScalarCue {
    pub evidence: [usize; 2],
    /// Exact reduced rational literal, interpreted only as a candidate.
    pub value: String,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct RelationProposal {
    pub lhs: [usize; 2],
    pub rhs: Vec<[usize; 2]>,
    pub factor: Option<ScalarCue>,
    pub offset: Option<ScalarCue>,
    pub anchor: [usize; 3],
    pub region: [usize; 2],
    pub admissible: bool,
}
#[derive(Debug, Serialize)]
pub struct Composition {
    pub relations: Vec<RelationProposal>,
    pub trials: usize,
    pub budget_exhausted: bool,
    pub unresolved_scalar_spans: usize,
    pub admissible: bool,
}
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Ranked {
    span: ByteSpan,
    rank: usize,
}
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Coeff {
    field: usize,
    item: Ranked,
    value: N,
}
fn parts(s: ByteSpan) -> [usize; 2] {
    [s.start, s.end]
}
fn overlaps(a: ByteSpan, b: ByteSpan) -> bool {
    a.start.max(b.start) < a.end.min(b.end)
}
fn region(s: &str) -> Vec<ByteSpan> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, c) in s.char_indices() {
        let end = i + c.len_utf8();
        let boundary = matches!(c, '!' | '?' | ';')
            || (c == '.' && s[end..].chars().next().is_none_or(char::is_whitespace));
        if boundary {
            out.push(ByteSpan { start, end });
            start = end;
        }
    }
    out.push(ByteSpan {
        start,
        end: s.len(),
    });
    out
}
fn number_word(w: &str) -> Option<N> {
    Some(N::int(match w {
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
        _ => return None,
    }))
}
fn ratio_word(w: &str) -> Option<N> {
    match w {
        "twice" | "double" => Some(N::int(2)),
        "triple" => Some(N::int(3)),
        "half" => N::new(1, 2),
        "quarter" => N::new(1, 4),
        "third" => N::new(1, 3),
        _ => None,
    }
}
fn is_word_or_slash(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '/')
}
/// Source-local scalar extraction, not permissive numeric repair. A malformed
/// denominator, multiple competing numbers, or ambiguous sign has no value.
fn decimal_literals(text: &str) -> Option<Vec<N>> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i + 1 < b.len() && matches!(b[i], b'.' | b'/') && b[i + 1].is_ascii_digit() {
            i += 1;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
        }
        let left = text.get(..start)?.chars().next_back();
        let right = text.get(i..)?.chars().next();
        if left.is_some_and(|c| matches!(c, '-' | '−' | '+')) {
            return None;
        }
        if left.is_some_and(is_word_or_slash) || right.is_some_and(is_word_or_slash) {
            continue;
        }
        out.push(N::parse(text.get(start..i)?, false)?);
    }
    Some(out)
}
fn scalar(text: &str, field: usize) -> Option<N> {
    let low = text.to_lowercase();
    let mut words: Vec<&str> = low
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|w| !w.is_empty())
        .collect();
    // Literal percent may be adjacent to a word; make it a separate marker.
    if low.contains('%') && !words.contains(&"%") {
        words.push("%");
    }
    let has = |w| words.contains(&w);
    let mut ds = decimal_literals(&low)?;
    ds.extend(words.iter().filter_map(|w| number_word(w)));
    let rs: Vec<_> = words.iter().filter_map(|w| ratio_word(w)).collect();
    if ds.len() > 1 || rs.len() > 1 {
        return None;
    }
    let negative = ["less", "fewer", "younger", "minus"].iter().any(|w| has(w));
    let positive = ["more", "older", "plus", "add"].iter().any(|w| has(w));
    if positive && negative {
        return None;
    }
    let sign = if negative { N::int(-1) } else { N::ONE };
    let percent = has("%") || has("percent");
    if field == 2 {
        if has("times")
            && [
                "more", "less", "fewer", "younger", "older", "faster", "slower",
            ]
            .iter()
            .any(|w| has(w))
        {
            return None;
        }
        if percent {
            if ds.len() != 1 || !rs.is_empty() {
                return None;
            }
            let rate = ds[0].div(N::int(100))?;
            return if ["more", "less", "fewer"].iter().any(|w| has(w)) {
                N::ONE.add(sign.mul(rate)?)
            } else {
                Some(rate)
            };
        }
        if rs.len() == 1 && ds.is_empty() && !has("dozen") {
            return Some(rs[0]);
        }
        if ds.len() == 1 && rs.is_empty() && has("times") {
            return Some(ds[0]);
        }
        return None;
    }
    if field != 3 || has("times") || percent || !(positive || negative) {
        return None;
    }
    if has("dozen") {
        if ds.len() + rs.len() > 1 {
            return None;
        }
        return sign
            .mul(ds.first().or(rs.first()).copied().unwrap_or(N::ONE))?
            .mul(N::int(12));
    }
    if ds.len() == 1 && rs.is_empty() {
        return sign.mul(ds[0]);
    }
    None
}
// Expansion beyond the selected cue is limited to the neighboring word.
// A compressed span must not hide an ambiguous "times more/faster" or
// cut a signed/fractional number in half.
fn partitive_fraction(text: &str) -> Option<N> {
    let low = text.to_ascii_lowercase();
    let normalized = low.replace('-', " ");
    let w: Vec<_> = normalized.split_ascii_whitespace().collect();
    let den = |s: &str| {
        Some(N::int(match s {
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
    };
    let n = match w.as_slice() {
        [a] if a.contains('/') => N::parse(a, false)?,
        [a] if matches!(
            *a,
            "half"
                | "third"
                | "quarter"
                | "fourth"
                | "fifth"
                | "sixth"
                | "seventh"
                | "eighth"
                | "ninth"
                | "tenth"
        ) =>
        {
            N::ONE.div(den(a)?)?
        }
        [a, b] => (if *a == "a" {
            Some(N::ONE)
        } else {
            number_word(a).or_else(|| N::parse(a, false))
        })?
        .div(den(b)?)?,
        _ => return None,
    };
    (n >= N::ZERO && n <= N::ONE).then_some(n)
}
fn scalar_at(text: &str, span: ByteSpan, field: usize) -> Option<N> {
    let raw = text.get(span.start..span.end)?;
    let left = text.get(..span.start)?.chars().next_back();
    let right = text.get(span.end..)?.chars().next();
    let first = raw.chars().next()?;
    let last = raw.chars().next_back()?;
    if left.is_some_and(|c| first.is_alphanumeric() && c.is_alphanumeric())
        || right.is_some_and(|c| last.is_alphanumeric() && c.is_alphanumeric())
        || (first.is_ascii_digit()
            && left.is_some_and(|c| matches!(c, '/' | '.' | ',' | '-' | '−' | '+')))
        || (last.is_ascii_digit() && right.is_some_and(|c| matches!(c, '/' | '.')))
    {
        return None;
    }
    if field == 2 {
        let local = raw.to_ascii_lowercase();
        let words: Vec<_> = local
            .split(|c: char| !c.is_ascii_alphabetic())
            .filter(|w| !w.is_empty())
            .collect();
        let ratio = |w: &str| {
            matches!(
                w,
                "times" | "twice" | "double" | "triple" | "half" | "quarter" | "third"
            )
        };
        let comparative = |w: &str| {
            matches!(
                w,
                "more" | "less" | "fewer" | "younger" | "older" | "faster" | "slower"
            )
        };
        if words.windows(2).any(|w| ratio(w[0]) && comparative(w[1])) {
            return None;
        }
        if words.last().is_some_and(|w| ratio(w)) {
            let tail = text.get(span.end..)?.trim_start();
            // No crossing punctuation or sentence boundaries in the look-ahead.
            let next = tail
                .split(|c: char| !c.is_ascii_alphabetic())
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            if comparative(next.as_str()) {
                return None;
            }
        }
        // Percent cue with a truncated comparative suffix must not be used as
        // a bare fraction when the full source says "percent more/less".
        if raw.trim_end().ends_with('%') || words.last() == Some(&"percent") {
            let next = text
                .get(span.end..)?
                .trim_start()
                .split(|c: char| !c.is_ascii_alphabetic())
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            if comparative(&next) {
                return None;
            }
        }
    }
    if field == 2 {
        let next = text
            .get(span.end..)?
            .trim_start()
            .split(|c: char| !c.is_ascii_alphabetic())
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if next == "of" {
            if let Some(n) = partitive_fraction(raw) {
                return Some(n);
            }
        }
    }
    scalar(raw, field)
}
fn cue(c: Coeff) -> ScalarCue {
    let (a, b) = c.value.rational_pair();
    ScalarCue {
        evidence: parts(c.item.span),
        value: if b == 1 {
            a.to_string()
        } else {
            format!("{a}/{b}")
        },
    }
}
/// Text and proposal source must be the same source part. The caller retains
/// document identity; no question/passage mixture is accepted by this API.
/// All output is explicitly non-admissible, even if a candidate is unique.
pub fn compose(text: &str, proposals: &[SpanProposal]) -> Result<Composition, RelationError> {
    if text.len() > MAX_TEXT || proposals.len() > MAX_FIELD * 4 {
        return Err(RelationError::Budget);
    }
    let mut fields: [Vec<Ranked>; 4] = std::array::from_fn(|_| Vec::new());
    for p in proposals {
        let f = fields.get_mut(p.field).ok_or(RelationError::Shape)?;
        if p.admissible || f.len() >= MAX_FIELD {
            return Err(RelationError::Shape);
        }
        if text
            .get(p.span.start..p.span.end)
            .is_none_or(|s| s.trim().is_empty())
        {
            return Err(RelationError::Source);
        }
        if f.iter().any(|r| r.span == p.span) {
            return Err(RelationError::Shape);
        }
        f.push(Ranked {
            span: p.span,
            rank: f.len(),
        });
    }
    let mut report = Composition {
        relations: vec![],
        trials: 0,
        budget_exhausted: false,
        unresolved_scalar_spans: 0,
        admissible: false,
    };
    let mut seen = BTreeSet::new();
    'regions: for reg in region(text) {
        let fs: [Vec<Ranked>; 4] = std::array::from_fn(|f| {
            fields[f]
                .iter()
                .copied()
                .filter(|x| reg.start <= x.span.start && x.span.end <= reg.end)
                .collect()
        });
        let mut coeff = Vec::new();
        for (f, items) in fs.iter().enumerate().skip(2) {
            for &r in items {
                if let Some(value) = scalar_at(text, r.span, f) {
                    coeff.push(Coeff {
                        field: f,
                        item: r,
                        value,
                    });
                } else {
                    report.unresolved_scalar_spans += 1;
                }
            }
        }
        for &anchor in &coeff {
            let others: Vec<_> = std::iter::once(None)
                .chain(
                    coeff
                        .iter()
                        .copied()
                        .filter(|z| {
                            z.field != anchor.field && !overlaps(z.item.span, anchor.item.span)
                        })
                        .map(Some),
                )
                .collect();
            let mut scored = Vec::new();
            'pairs: for &x in &fs[0] {
                for &y in &fs[1] {
                    for &z in &others {
                        if report.trials >= MAX_TRIALS {
                            report.budget_exhausted = true;
                            break 'pairs;
                        }
                        report.trials += 1;
                        if overlaps(x.span, y.span) {
                            continue;
                        }
                        let spans = [
                            Some(x.span),
                            Some(y.span),
                            Some(anchor.item.span),
                            z.map(|a| a.item.span),
                        ];
                        let lo = spans
                            .iter()
                            .flatten()
                            .map(|s| s.start)
                            .min()
                            .expect("roles");
                        let hi = spans.iter().flatten().map(|s| s.end).max().expect("roles");
                        let rank =
                            x.rank + y.rank + anchor.item.rank + z.map_or(0, |c| c.item.rank);
                        let key = (rank, hi - lo, x.span.start > y.span.start, x, y, z);
                        let (factor, offset) = if anchor.field == 2 {
                            (Some(anchor), z)
                        } else {
                            (z, Some(anchor))
                        };
                        let r = RelationProposal {
                            lhs: parts(x.span),
                            rhs: vec![parts(y.span)],
                            factor: factor.map(cue),
                            offset: offset.map(cue),
                            anchor: [anchor.field, anchor.item.span.start, anchor.item.span.end],
                            region: parts(reg),
                            admissible: false,
                        };
                        scored.push((key, r));
                    }
                }
            }
            scored.sort_by_key(|(k, _)| *k);
            for (_, r) in scored.into_iter().take(PER_ANCHOR) {
                // Different derivations can supply the same exact source tuple;
                // keep first occurrence, not a numerically equivalent formula.
                let key = (
                    r.region,
                    r.lhs,
                    r.rhs.clone(),
                    r.factor.clone(),
                    r.offset.clone(),
                );
                if seen.insert(key) {
                    report.relations.push(r);
                }
            }
            if report.budget_exhausted {
                break 'regions;
            }
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(text: &str, field: usize, word: &str) -> SpanProposal {
        let start = text.find(word).unwrap();
        SpanProposal {
            field,
            span: ByteSpan {
                start,
                end: start + word.len(),
            },
            score: 0,
            admissible: false,
        }
    }
    #[test]
    fn affine_order_and_exact_rationals() {
        let t = "Ada has 5 more than twice as many apples as Bea.";
        let props = [
            p(t, 0, "Ada"),
            p(t, 1, "Bea"),
            p(t, 2, "twice"),
            p(t, 3, "5 more"),
        ];
        let r = compose(t, &props).unwrap();
        assert!(r.relations.iter().any(|x| x.lhs == [0, 3]
            && x.rhs == vec![parts(props[1].span)]
            && x.factor.as_ref().is_some_and(|c| c.value == "2")
            && x.offset.as_ref().is_some_and(|c| c.value == "5")));
        assert!(r.relations.iter().all(|x| !x.admissible) && !r.admissible);
        assert_eq!(
            cue(Coeff {
                field: 2,
                item: Ranked {
                    span: props[2].span,
                    rank: 0
                },
                value: scalar("12.5% less", 2).unwrap()
            })
            .value,
            "7/8"
        );
    }
    #[test]
    fn refuse_ambiguous_multipliers_and_bad_fraction() {
        assert!(scalar("three times more", 2).is_none());
        assert!(scalar("3/0 times", 2).is_none());
        assert!(scalar("5 more less", 3).is_none());
        assert_eq!(scalar("half a dozen more", 3), Some(N::int(6)));
    }
    #[test]
    fn shortened_cues_cannot_hide_ambiguity_or_sign() {
        let t = "Ada has 3 times more than Bea.";
        let a = p(t, 2, "3 times");
        assert!(scalar_at(t, a.span, 2).is_none());
        let t = "Ada has 20% more than Bea.";
        assert!(scalar_at(t, p(t, 2, "20%").span, 2).is_none());
        assert_eq!(scalar_at(t, p(t, 2, "20% more").span, 2), N::new(6, 5));
        let t = "Ada has -5 more than Bea.";
        assert!(scalar_at(t, p(t, 3, "5 more").span, 3).is_none());
        assert!(scalar_at(t, p(t, 3, "-5 more").span, 3).is_none());
    }
    #[test]
    fn rejects_cross_sentence_roles_and_invalid_access() {
        let t = "Ada has apples. Bea has twice as many.";
        let props = [p(t, 0, "Ada"), p(t, 1, "Bea"), p(t, 2, "twice")];
        assert!(compose(t, &props).unwrap().relations.is_empty());
        let mut bad = props[0].clone();
        bad.admissible = true;
        assert_eq!(compose(t, &[bad]).unwrap_err(), RelationError::Shape);
        let u = "Léa has apples";
        let mut bad = p(u, 0, "Léa");
        bad.span.start = 2;
        assert_eq!(compose(u, &[bad]).unwrap_err(), RelationError::Source);
    }
    #[test]
    fn exact_partitive_cues() {
        let t = "Three fourths of the visitors are residents.";
        assert_eq!(scalar_at(t, p(t, 2, "Three fourths").span, 2), N::new(3, 4));
        let t = "Ada spends 2/5 of her salary.";
        assert_eq!(scalar_at(t, p(t, 2, "2/5").span, 2), N::new(2, 5));
        assert!(partitive_fraction("7/5").is_none());
    }
    #[test]
    fn exhausted_budget_is_explicit() {
        let t="Ada Bea 2 times 3 more 4 times 5 more 6 times 7 more 8 times 9 more 10 times 11 more many items and other words.";
        let mut pp = Vec::new();
        for f in 0..=1 {
            for w in [
                "Ada", "Bea", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11",
            ] {
                pp.push(p(t, f, w));
            }
        }
        for w in ["2 times", "4 times", "6 times", "8 times", "10 times"] {
            pp.push(p(t, 2, w));
        }
        for w in ["3 more", "5 more", "7 more", "9 more", "11 more"] {
            pp.push(p(t, 3, w));
        }
        let x = compose(t, &pp).unwrap();
        assert!(x.trials <= MAX_TRIALS);
        // 10 anchors ×144×6 = 8640 trials; cap reached explicitly.
        assert_eq!(x.trials, MAX_TRIALS);
        assert!(x.budget_exhausted && !x.admissible);
    }
}
