//! Exact source-derived temporal numeric candidates. No model role or target supplied.
//! Internally uses Unicode scalar indices and converts them to checked IR byte spans.
//! English lexical time/duration forms only; no inferred timezone, calendar date, role or answer.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Witness {
    pub start: usize,
    pub end: usize,
    pub value: String,
    pub kind: &'static str,
    pub op: &'static str,
    pub operands: Vec<String>,
}
fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
fn at(s: &[char], i: usize) -> char {
    s.get(i).copied().unwrap_or('\0')
}
fn space(s: &[char], mut i: usize) -> usize {
    while at(s, i).is_whitespace() {
        i += 1;
    }
    i
}
fn ws(s: &[char], i: usize) -> Option<usize> {
    let j = space(s, i);
    (j > i).then_some(j)
}
fn lit(s: &[char], i: usize, w: &str) -> Option<usize> {
    let n = w.len();
    let e = i.checked_add(n)?;
    let p = s.get(i..e)?;
    p.iter()
        .zip(w.chars())
        .all(|(a, b)| a.eq_ignore_ascii_case(&b))
        .then_some(e)
}
fn word(s: &[char], i: usize, w: &str) -> Option<usize> {
    let j = lit(s, i, w)?;
    (!is_word(at(s, j))).then_some(j)
}
fn one_of(s: &[char], i: usize, words: &[&'static str]) -> Option<(&'static str, usize)> {
    words.iter().find_map(|&w| word(s, i, w).map(|j| (w, j)))
}
fn digits(s: &[char], i: usize) -> usize {
    let mut j = i;
    while at(s, j).is_ascii_digit() {
        j += 1;
    }
    j
}
fn num(s: &[char], i: usize, j: usize) -> Option<u32> {
    s.get(i..j)?.iter().collect::<String>().parse().ok()
}
// Unsupported numeric expressions must not masquerade as scalar suffixes.
// Separators are recognized only to protect occurrence identity, not to
// infer fraction, signed amount, range, or locale-specific semantics.
fn grouping_separator(c: char) -> bool {
    matches!(c, ',' | '\'' | '\u{2019}')
}
fn attached_sign(c: char) -> bool {
    matches!(
        c,
        '+' | '-' | '\u{2212}' | '\u{00b1}' | '\u{2010}'..='\u{2015}'
    )
}
fn fraction_separator(c: char) -> bool {
    matches!(c, '/' | '\u{2044}' | '\u{2215}')
}
fn before_space(s: &[char], mut i: usize) -> usize {
    while i > 0 && s[i - 1].is_whitespace() {
        i -= 1;
    }
    i
}
fn numeric_tail(s: &[char], mut e: usize) -> bool {
    if e == 0 {
        return false;
    }
    if s[e - 1].is_ascii_digit() {
        return true;
    }
    // A numeric clock followed by an explicit am/pm marker is a possible
    // left endpoint of an unsupported range as well.
    if s[e - 1] == '.' {
        e -= 1;
    }
    if e == 0 || !s[e - 1].eq_ignore_ascii_case(&'m') {
        return false;
    }
    e -= 1;
    if e > 0 && s[e - 1] == '.' {
        e -= 1;
    }
    if e == 0 || !matches!(s[e - 1].to_ascii_lowercase(), 'a' | 'p') {
        return false;
    }
    e = before_space(s, e - 1);
    e > 0 && s[e - 1].is_ascii_digit()
}
pub(super) fn unsupported_numeric_suffix(s: &[char], i: usize) -> bool {
    if i == 0 || !at(s, i).is_ascii_digit() {
        return false;
    }
    let prev = s[i - 1];
    if attached_sign(prev) || fraction_separator(prev) {
        return true;
    }
    if i >= 2 && grouping_separator(prev) && s[i - 2].is_ascii_digit() {
        return true;
    }
    let e = before_space(s, i);
    // Explicit arithmetic signs are not prose dashes even when spaced.
    if e > 0 && matches!(s[e - 1], '+' | '-' | '\u{2212}' | '\u{00b1}') {
        return true;
    }
    if e < i && e > 0 && s[e - 1].is_ascii_digit() {
        // Adjacent digit runs separated only by whitespace may form a
        // grouped or mixed number. Refuse rather than choose the suffix.
        return true;
    }
    e > 0
        && (attached_sign(s[e - 1]) || fraction_separator(s[e - 1]))
        && numeric_tail(s, before_space(s, e - 1))
}
fn numeric_continuation(s: &[char], i: usize) -> bool {
    let c = at(s, i);
    let next = at(s, i + 1);
    let sep = space(s, i);
    let after_sep = at(s, sep);
    is_word(c)
        || c == ':'
        || (grouping_separator(c) && next.is_ascii_digit())
        || (c == '.' && (is_word(next) || ".:".contains(next)))
        || ((attached_sign(after_sep) || fraction_separator(after_sep))
            && at(s, space(s, sep + 1)).is_ascii_digit())
        || (sep > i && after_sep.is_ascii_digit())
}
fn boundary(s: &[char], i: usize, extra: &str) -> bool {
    i == 0 || (!is_word(s[i - 1]) && !extra.contains(s[i - 1]) && !unsupported_numeric_suffix(s, i))
}
fn clock(s: &[char], i: usize) -> Option<(usize, u32, u32, bool)> {
    if !boundary(s, i, ".:+-") {
        return None;
    }
    let j = digits(s, i);
    if !(1..=2).contains(&(j - i)) {
        return None;
    }
    let h = num(s, i, j)?;
    let mut e = j;
    let mut m = 0;
    if at(s, e) == ':' {
        e += 1;
        let q = digits(s, e);
        if q - e != 2 {
            return None;
        }
        m = num(s, e, q)?;
        e = q;
    }
    let k = space(s, e);
    let p = match at(s, k).to_ascii_lowercase() {
        'a' => false,
        'p' => true,
        _ => return None,
    };
    let mut k = k + 1;
    if at(s, k) == '.' {
        k += 1;
    }
    if !at(s, k).eq_ignore_ascii_case(&'m') {
        return None;
    }
    k += 1;
    if at(s, k) == '.' {
        k += 1
    }
    if numeric_continuation(s, k) || at(s, k) == '.' || !(1..=12).contains(&h) || m > 59 {
        return None;
    }
    Some((k, h, m, p))
}
fn colon(s: &[char], i: usize) -> Option<(usize, u32, u32)> {
    if !boundary(s, i, ".:+-") {
        return None;
    }
    let j = digits(s, i);
    if !(1..=2).contains(&(j - i)) || at(s, j) != ':' {
        return None;
    }
    let k = digits(s, j + 1);
    if k - j - 1 != 2 || numeric_continuation(s, k) {
        return None;
    }
    let h = num(s, i, j)?;
    let m = num(s, j + 1, k)?;
    (h <= 23 && m < 60).then_some((k, h, m))
}
fn ordinal(s: &[char], i: usize) -> Option<(usize, String, String)> {
    if !boundary(s, i, ".") || !matches!(at(s, i), '1'..='9') {
        return None;
    }
    let j = digits(s, i);
    let n = num(s, std::cmp::max(i, j.saturating_sub(2)), j)?;
    let suffix = if (11..=13).contains(&(n % 100)) {
        "th"
    } else {
        match n % 10 {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        }
    };
    let k = word(s, j, suffix)?;
    Some((k, s[i..j].iter().collect(), suffix.to_owned()))
}
fn article(s: &[char], i: usize) -> Option<usize> {
    let (_, j) = one_of(s, i, &["an", "a"])?;
    Some(j)
}
fn duration(s: &[char], i: usize) -> Option<(usize, &'static str, &'static str)> {
    if !boundary(s, i, "") {
        return None;
    }
    // Longest, specific construction wins over its shorter article/unit prefix.
    if let Some((_, a)) = one_of(s, i, &["one", "an", "a"]) {
        if let Some(j) = (|| {
            let b = word(s, ws(s, a)?, "hour")?;
            let c = word(s, ws(s, b)?, "and")?;
            let d = word(s, ws(s, c)?, "a")?;
            word(s, ws(s, d)?, "half")
        })() {
            return Some((j, "1.5", "hour"));
        }
    }
    let part = one_of(s, i, &["half", "a quarter", "quarter"]);
    if let Some((p, j)) = part {
        if let Some(k) = (|| {
            let j = ws(s, j)?;
            let j = if let Some(k) = word(s, j, "of") {
                ws(s, k)?
            } else {
                j
            };
            let j = article(s, j)?;
            word(s, ws(s, j)?, "hour")
        })() {
            return Some((k, if p == "half" { "0.5" } else { "0.25" }, "hour"));
        }
    }
    let j = article(s, i)?;
    let (unit, k) = one_of(
        s,
        ws(s, j)?,
        &["hour", "minute", "day", "week", "month", "year"],
    )?;
    Some((k, "1", unit))
}
fn relative(s: &[char], i: usize) -> Option<(usize, u32, i32)> {
    if !boundary(s, i, "") {
        return None;
    }
    let (part, j) = if let Some(k) = word(s, i, "half") {
        ("half", k)
    } else if let Some(k) = word(s, i, "quarter") {
        ("quarter", k)
    } else {
        let a = word(s, i, "a")?;
        ("quarter", word(s, ws(s, a)?, "quarter")?)
    };
    let (rel, j) = one_of(s, ws(s, j)?, &["past", "to"])?;
    let k = ws(s, j)?;
    let j = digits(s, k);
    let (n, e) = if j > k {
        let n = num(s, k, j)?;
        if !(1..=12).contains(&n) || j - k > 2 {
            return None;
        }
        (n, j)
    } else {
        let words = [
            "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
            "eleven", "twelve",
        ];
        let (w, e) = one_of(s, k, &words)?;
        ((words.iter().position(|x| *x == w)? + 1) as u32, e)
    };
    if numeric_continuation(s, e) || part == "half" && rel == "to" {
        return None;
    }
    let delta = if part == "half" {
        30
    } else if rel == "to" {
        -15
    } else {
        15
    };
    Some((e, n, delta))
}
fn kind_duration(u: &str) -> &'static str {
    match u {
        "hour" => "duration_hour",
        "minute" => "duration_minute",
        "day" => "duration_day",
        "week" => "duration_week",
        "month" => "duration_month",
        "year" => "duration_year",
        _ => unreachable!(),
    }
}
fn push(
    out: &mut Vec<Witness>,
    span: (usize, usize),
    value: String,
    kind: &'static str,
    op: &'static str,
    operands: Vec<String>,
) {
    out.push(Witness {
        start: span.0,
        end: span.1,
        value,
        kind,
        op,
        operands,
    })
}
pub(super) fn temporal_spans(text: &str) -> Vec<Witness> {
    let s: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut clock_covered = 0;
    let mut duration_covered = 0;
    let mut rel_covered = 0;
    let mut bound_covered = 0;
    for i in 0..s.len() {
        if i >= clock_covered {
            if let Some((e, h, m, p)) = clock(&s, i) {
                clock_covered = e;
                let args = vec![h.to_string(), m.to_string(), u32::from(p).to_string()];
                push(
                    &mut out,
                    (i, e),
                    h.to_string(),
                    "hour12",
                    "CLOCK_EXPLICIT_MERIDIEM",
                    args.clone(),
                );
                push(
                    &mut out,
                    (i, e),
                    m.to_string(),
                    "minute",
                    "CLOCK_EXPLICIT_MERIDIEM",
                    args,
                );
                push(
                    &mut out,
                    (i, e),
                    (h % 12 + 12 * u32::from(p)).to_string(),
                    "hour24",
                    "H12_TO_H24",
                    vec![h.to_string(), u32::from(p).to_string()],
                );
            } else if let Some((e, h, m)) = colon(&s, i) {
                push(
                    &mut out,
                    (i, e),
                    h.to_string(),
                    "clock_hour_unresolved_meridiem",
                    "CLOCK_COLON",
                    vec![h.to_string(), m.to_string()],
                );
                push(
                    &mut out,
                    (i, e),
                    m.to_string(),
                    "minute",
                    "CLOCK_COLON",
                    vec![h.to_string(), m.to_string()],
                );
                if h == 0 || h > 12 {
                    push(
                        &mut out,
                        (i, e),
                        ((h + 11) % 12 + 1).to_string(),
                        "hour12",
                        "H24_TO_H12",
                        vec![h.to_string()],
                    );
                }
            }
        }
        if let Some((e, n, suf)) = ordinal(&s, i) {
            push(
                &mut out,
                (i, e),
                n,
                "ordinal",
                "VALIDATED_ORDINAL_SUFFIX",
                vec![suf],
            );
        }
        if i >= duration_covered {
            if let Some((e, n, u)) = duration(&s, i) {
                duration_covered = e;
                push(
                    &mut out,
                    (i, e),
                    n.into(),
                    kind_duration(u),
                    "EXPLICIT_DURATION_PHRASE",
                    vec![n.into(), u.into()],
                );
                if u == "hour" {
                    let minute = match n {
                        "1" => "60",
                        "1.5" => "90",
                        "0.5" => "30",
                        "0.25" => "15",
                        _ => unreachable!(),
                    };
                    push(
                        &mut out,
                        (i, e),
                        minute.into(),
                        "duration_minute",
                        "HOURS_TO_MINUTES",
                        vec![n.into(), "60".into()],
                    );
                }
            }
        }
        if i >= bound_covered && boundary(&s, i, "") {
            if let Some((w, e)) = one_of(&s, i, &["midnight", "noon"]) {
                bound_covered = e;
                push(
                    &mut out,
                    (i, e),
                    "12".into(),
                    "hour12",
                    "CIVIL_CLOCK_BOUNDARY",
                    vec![w.into()],
                );
                push(
                    &mut out,
                    (i, e),
                    if w == "noon" { "12" } else { "0" }.into(),
                    "hour24",
                    "CIVIL_CLOCK_BOUNDARY",
                    vec![w.into()],
                );
                push(
                    &mut out,
                    (i, e),
                    "0".into(),
                    "minute",
                    "CIVIL_CLOCK_BOUNDARY",
                    vec![w.into()],
                );
            }
        }
        if i >= rel_covered {
            if let Some((e, h, d)) = relative(&s, i) {
                rel_covered = e;
                let m = (h as i32 * 60 + d).rem_euclid(720);
                let hour = (m / 60 - 1).rem_euclid(12) + 1;
                let a = vec![h.to_string(), d.to_string()];
                push(
                    &mut out,
                    (i, e),
                    hour.to_string(),
                    "hour12",
                    "RELATIVE_CLOCK_MOD_12",
                    a.clone(),
                );
                push(
                    &mut out,
                    (i, e),
                    (m % 60).to_string(),
                    "minute",
                    "RELATIVE_CLOCK_MOD_12",
                    a,
                );
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

use super::super::{source_bounds_research, IrError, Source, Span};
use super::temporal_bundle::{self, Bundle, Match, Operand};
use serde::Serialize;
use sml_core::tutor::hash::Digest;

/// A candidate transformation with exact source evidence, never a semantic
/// selection. Time-of-day and duration remain different typed kinds.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct TemporalCandidate {
    pub span: Span,
    pub exact_value: String,
    pub kind: &'static str,
    pub operation: &'static str,
    pub operands: Vec<String>,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct TemporalInventory {
    pub schema: &'static str,
    pub lexical_scope: &'static str,
    pub question_sha256: String,
    pub passage_sha256: String,
    /// Existing flat lexical candidates are unchanged. Bundles are additive,
    /// never a replacement for raw or flat source evidence.
    pub candidates: Vec<TemporalCandidate>,
    /// Source-part IDs: 0 = question, 1 = passage. Both have turn 0.
    /// No source ID implies a semantic role.
    pub bundles: Vec<Bundle>,
    pub semantic_role_certified: bool,
    pub answer_admissible: bool,
}
fn collect(text: &str, source: Source) -> Result<Vec<TemporalCandidate>, IrError> {
    let offsets: Vec<_> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(text.len()))
        .collect();
    temporal_spans(text)
        .into_iter()
        .map(|w| {
            let start = *offsets.get(w.start).ok_or(IrError::Source)?;
            let end = *offsets.get(w.end).ok_or(IrError::Source)?;
            if start >= end || text.get(start..end).is_none() {
                return Err(IrError::Source);
            }
            Ok(TemporalCandidate {
                span: Span { source, start, end },
                exact_value: w.value,
                kind: w.kind,
                operation: w.op,
                operands: w.operands,
            })
        })
        .collect()
}
/// Research-only perception: accepts one intact source part under the existing
/// IR research bounds. Does not change the default numeric reader or bank.
pub fn inventory(q: &str, p: &str) -> Result<TemporalInventory, IrError> {
    source_bounds_research(q, p)?;
    let mut candidates = collect(q, Source::Question)?;
    candidates.extend(collect(p, Source::Passage)?);
    let mut bundles = temporal_bundle::bundles(0, 0, q).ok_or(IrError::Source)?;
    bundles.extend(temporal_bundle::bundles(1, 0, p).ok_or(IrError::Source)?);
    Ok(TemporalInventory {
        schema: "sml_temporal_source_candidates_v2",
        lexical_scope: "english_lexical_ascii_time",
        question_sha256: Digest::of(q.as_bytes()).to_hex(),
        passage_sha256: Digest::of(p.as_bytes()).to_hex(),
        candidates,
        bundles,
        semantic_role_certified: false,
        answer_admissible: false,
    })
}
/// Recompute the complete inventory from current exact source. A valid
/// occurrence is necessary evidence, not an accepted mathematical answer.
pub fn verify(q: &str, p: &str, supplied: &TemporalInventory) -> Result<(), IrError> {
    if inventory(q, p)? != *supplied {
        return Err(IrError::Source);
    }
    Ok(())
}
/// Verify current full source custody before computing optional typed support.
/// The caller provides proposed operands, never accepted semantic roles.
/// None, ambiguity, conflict or budget refusal is diagnostic only: the
/// original numerical reader and flat evidence remain available.
pub fn coherent_support(
    q: &str,
    p: &str,
    supplied: &TemporalInventory,
    proposed: &[Operand],
) -> Result<Match, IrError> {
    verify(q, p, supplied)?;
    let Some(budget) = temporal_bundle::full_budget(proposed.len(), supplied.bundles.len()) else {
        return Ok(Match::Budget);
    };
    Ok(temporal_bundle::match_operands(
        proposed,
        &supplied.bundles,
        budget,
    ))
}

#[cfg(test)]
mod adapter_tests {
    use super::*;
    #[test]
    fn exact_byte_spans_and_distinct_source_identity() {
        let q = "é 3:30pm";
        let p = "after 3:30pm";
        let a = inventory(q, p).unwrap();
        assert_eq!(a.candidates.len(), 6);
        assert_eq!(a.bundles.len(), 2);
        for c in &a.candidates {
            let raw = match c.span.source {
                Source::Question => q,
                Source::Passage => p,
            };
            assert_eq!(raw.get(c.span.start..c.span.end), Some("3:30pm"));
            assert!(!a.semantic_role_certified && !a.answer_admissible);
        }
        assert_eq!(verify(q, p, &a), Ok(()));
        assert_eq!(verify("e 3:30pm", p, &a), Err(IrError::Source));
        let mut b = a.clone();
        b.candidates[0].exact_value = "999".into();
        assert_eq!(verify(q, p, &b), Err(IrError::Source));
    }
    #[test]
    fn exact_custody_and_additive_bundle_support() {
        use temporal_bundle::{Kind, Requirement};
        let q = "Meet at 3:30pm or 4:45pm";
        let p = "Allow 30 minutes.";
        let a = inventory(q, p).unwrap();
        let r = |kind, v: &str| Requirement {
            kind,
            value: Some(v.into()),
        };
        let clock = |h, m| {
            vec![
                r(Kind::Hour12, h),
                r(Kind::ClockMinute, m),
                r(Kind::Meridiem, "1"),
            ]
        };
        let good = vec![
            clock("3", "30"),
            clock("4", "45"),
            vec![r(Kind::DurationMinute, "30")],
        ];
        let Match::Unique(ids) = coherent_support(q, p, &a, &good).unwrap() else {
            panic!("coherent source evidence")
        };
        assert_eq!(ids.len(), 3);
        assert_eq!(ids[2].speaker, 1);
        assert_eq!(
            coherent_support(q, p, &a, &[clock("3", "45")]),
            Ok(Match::None)
        );
        let mut tampered = a.clone();
        tampered.bundles[0].projections[0].value = "999".into();
        assert_eq!(
            coherent_support(q, p, &tampered, &good),
            Err(IrError::Source)
        );
        assert_eq!(
            coherent_support("Meet at 3:30pm", p, &a, &good),
            Err(IrError::Source)
        );
        assert!(!a.answer_admissible && !a.semantic_role_certified);
        assert!(a
            .candidates
            .iter()
            .any(|c| c.kind == "minute" && c.exact_value == "30"));
    }
    #[test]
    fn range_and_scope_refusal() {
        assert!(inventory("", "").is_err());
        assert!(inventory("3:30pm", "").is_ok());
        assert!(inventory("at 13am or 6:60", "")
            .unwrap()
            .candidates
            .is_empty());
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn has(s: &str, k: &str, v: &str) -> bool {
        temporal_spans(s)
            .iter()
            .any(|x| x.kind == k && x.value == v)
    }
    #[test]
    fn clocks() {
        assert!(has("3:30pm", "hour24", "15"));
        assert!(has("12am", "hour24", "0"));
        assert!(has("12pm", "hour24", "12"));
        assert!(has("14:25", "hour12", "2"));
        assert!(!has("6:30", "hour24", "6"));
        assert!(temporal_spans("99:99pm or 13am or 6:60").is_empty());
    }
    #[test]
    fn durations() {
        assert!(has("an hour and a half", "duration_minute", "90"));
        assert!(has("half an hour", "duration_hour", "0.5"));
        assert!(has("a quarter of an hour", "duration_minute", "15"));
        assert!(has("a day", "duration_day", "1"));
        assert!(temporal_spans("do a thing").is_empty());
    }
    #[test]
    fn order() {
        assert!(has("21st", "ordinal", "21"));
        assert!(has("12th", "ordinal", "12"));
        assert!(temporal_spans("13rd 11st").is_empty());
    }
    #[test]
    fn relative_times() {
        assert!(has("quarter to one", "hour12", "12"));
        assert!(has("quarter to one", "minute", "45"));
        assert!(has("half past twelve", "minute", "30"));
        assert!(temporal_spans("half to three").is_empty());
        assert!(has("noon", "hour24", "12"));
    }
    #[test]
    fn unicode_span() {
        let s = "é 3:30pm";
        assert!(temporal_spans(s).iter().all(|w| w.start == 2 && w.end == 8));
    }
}

#[cfg(test)]
mod review_regressions {
    use super::*;
    use temporal_bundle::{Kind, Requirement};

    #[test]
    fn grouped_numerals_never_certify_a_partial_temporal_quantity() {
        for text in [
            "Wait 1,000 hours",
            "Wait 1,234 hours",
            "Wait 3,5 hours",
            "At 1,23:45",
            "At 1,3pm",
            "quarter to 1,000",
            "Rank 1,021st",
            "Wait 1'000 hours",
            "Wait 1\u{202f}000 hours",
            "Wait 1\u{00a0}000 hours",
        ] {
            let a = inventory(text, "").unwrap();
            assert!(
                a.candidates.is_empty() && a.bundles.is_empty(),
                "{text}: {a:?}"
            );
            let proposed = vec![vec![Requirement {
                kind: Kind::DurationHour,
                value: None,
            }]];
            assert_eq!(
                coherent_support(text, "", &a, &proposed),
                Ok(Match::None),
                "{text}"
            );
        }
    }

    #[test]
    fn punctuation_does_not_remove_valid_temporal_support() {
        for (text, kind, value) in [
            ("Meet at 14:25", Kind::Hour24, "14"),
            ("quarter to one", Kind::ClockMinute, "45"),
            ("half past 3", Kind::ClockMinute, "30"),
            ("Wait 1.5 hours", Kind::DurationMinute, "90"),
        ] {
            let baseline = inventory(text, "").unwrap();
            let punctuated = format!("{text}.");
            let actual = inventory(&punctuated, "").unwrap();
            assert_eq!(actual.candidates, baseline.candidates, "{text}");
            assert_eq!(actual.bundles, baseline.bundles, "{text}");
            let proposed = vec![vec![Requirement {
                kind,
                value: Some(value.into()),
            }]];
            assert!(
                matches!(
                    coherent_support(&punctuated, "", &actual, &proposed),
                    Ok(Match::Unique(_))
                ),
                "{text}"
            );
        }
        for text in [
            "14:25.5",
            "14:25:30",
            "14:25.foo",
            "quarter to 1.5",
            "quarter to 1:30.5",
        ] {
            let a = inventory(text, "").unwrap();
            assert!(
                a.candidates.is_empty() && a.bundles.is_empty(),
                "{text}: {a:?}"
            );
        }
        let text = "Meet at 14:25, then wait 1.5 hours.";
        let a = inventory(text, "").unwrap();
        assert_eq!(a.bundles.len(), 2);
    }
}

#[cfg(test)]
mod maximal_numeric_regressions {
    use super::*;
    use temporal_bundle::{Kind, Requirement};

    #[test]
    fn unsupported_numeric_expressions_never_supply_scalar_suffixes() {
        let cases = [
            "Wait 1/2 hours",
            "Wait 1⁄2 hours",
            "Wait 1 / 2 hours",
            "Wait −5 hours",
            "Wait − 5 hours",
            "Wait - 5 hours",
            "Wait ± 5 hours",
            "Wait ±5 hours",
            "Wait 2–3 hours",
            "Wait 2 – 3 hours",
            "Wait 2-3 hours",
            "Wait 1’000 hours",
            "Wait 1 000 hours",
            "Wait 1\u{2009}000 hours",
            "Wait -5 hours",
            "14:25/15:30",
            "14:25 / 15:30",
            "14:25–15:30",
            "14:25 – 15:30",
            "3pm/4pm",
            "3pm – 4pm",
            "quarter to 1/2",
            "quarter to 1 – 2",
        ];
        let kinds = [
            Kind::DurationHour,
            Kind::DurationMinute,
            Kind::Hour12,
            Kind::Hour24,
            Kind::ClockMinute,
            Kind::UnresolvedHour,
        ];
        let mut bad = Vec::new();
        for text in cases {
            let a = inventory(text, "").unwrap();
            let false_support = kinds.into_iter().any(|kind| {
                let proposed = vec![vec![Requirement { kind, value: None }]];
                coherent_support(text, "", &a, &proposed).unwrap() != Match::None
            });
            if false_support || !a.candidates.is_empty() || !a.bundles.is_empty() {
                bad.push(text);
            }
        }
        assert!(bad.is_empty(), "false scalar/clock evidence: {bad:?}");
    }

    #[test]
    fn ordinary_punctuation_preserves_standalone_quantities() {
        for text in [
            "After lunch — 5 hours.",
            "For 2 weeks, wait 5 hours.",
            "Wait: 5 hours.",
            "Then 5 hours.",
        ] {
            let a = inventory(text, "").unwrap();
            let proposed = vec![vec![Requirement {
                kind: Kind::DurationHour,
                value: Some("5".into()),
            }]];
            assert!(
                matches!(
                    coherent_support(text, "", &a, &proposed),
                    Ok(Match::Unique(_))
                ),
                "{text}: {a:?}"
            );
        }
    }
}
