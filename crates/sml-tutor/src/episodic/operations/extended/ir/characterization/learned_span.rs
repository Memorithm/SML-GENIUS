//! Research-only semantic evidence retrieval. Ordered source spans are proposals,
//! not entities, mathematical relations, certificates, or production admissions.
//! Fit accepts caller-provided TRAIN annotations; inference receives only text.
use std::collections::{BTreeMap, BTreeSet};

const MAX_TEXT: usize = 16_384;
const MAX_TOKENS: usize = 512;
const MAX_PARTS: usize = 512;
const MAX_FEATURES: usize = 65_536;
const MAX_TOTAL_CANDIDATES: usize = 131_072;
const MAX_ANNOTATED_ANCHORS: usize = 2_048;
const MAX_SPAN_TOKENS: usize = 8;
const CAP: usize = 12;
const EPOCHS: usize = 8;
const NEG: usize = 32;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ByteSpan {
    pub start: usize,
    pub end: usize,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SpanError {
    Budget,
    DuplicatePart,
    InvalidEvidence,
    EmptyFit,
}
/// Question and passage are kept as different source parts, even if identical.
#[derive(Clone, Debug)]
pub struct SpanLesson<'a> {
    pub document: usize,
    pub question: bool,
    pub text: &'a str,
    /// Ordered slots: left role, right role, factor, offset.
    pub anchors: [Vec<ByteSpan>; 4],
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SpanProposal {
    pub field: usize,
    pub span: ByteSpan,
    pub score: i64,
    pub admissible: bool,
}
#[derive(Debug)]
pub struct SpanLearner {
    goal_profile: bool,
    vocab: BTreeMap<String, usize>,
    w: [Vec<i32>; 4],
    pub fit_pairs: usize,
    pub updates: usize,
    pub unrepresentable_anchors: usize,
    pub fit_support: [usize; 4],
}
#[derive(Debug)]
struct Token<'a> {
    raw: &'a str,
    low: String,
    span: ByteSpan,
}
fn tokenize(s: &str) -> Result<Vec<Token<'_>>, SpanError> {
    if s.len() > MAX_TEXT {
        return Err(SpanError::Budget);
    }
    let mut it = s.char_indices().peekable();
    let mut out = Vec::new();
    while let Some((lo, c)) = it.next() {
        if c.is_whitespace() {
            continue;
        }
        let mut hi = lo + c.len_utf8();
        if c.is_ascii_digit() {
            while let Some(&(j, x)) = it.peek() {
                if x.is_ascii_digit() {
                    it.next();
                    hi = j + x.len_utf8();
                } else if matches!(x, '.' | ',' | '/') {
                    let mut probe = it.clone();
                    probe.next();
                    if probe.peek().is_some_and(|(_, next)| next.is_ascii_digit()) {
                        it.next();
                        hi = j + x.len_utf8();
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }
        } else if c.is_alphabetic() {
            while let Some(&(j, x)) = it.peek() {
                if x.is_alphabetic() {
                    it.next();
                    hi = j + x.len_utf8();
                } else if matches!(x, '\'' | '’') {
                    let mut probe = it.clone();
                    probe.next();
                    if probe.peek().is_some_and(|(_, next)| next.is_alphabetic()) {
                        it.next();
                        hi = j + x.len_utf8();
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }
        }
        let raw = &s[lo..hi];
        out.push(Token {
            raw,
            low: raw.to_lowercase(),
            span: ByteSpan { start: lo, end: hi },
        });
        if out.len() > MAX_TOKENS {
            return Err(SpanError::Budget);
        }
    }
    Ok(out)
}
fn cue(w: &str) -> bool {
    matches!(
        w,
        "more"
            | "less"
            | "fewer"
            | "younger"
            | "older"
            | "twice"
            | "half"
            | "third"
            | "quarter"
            | "times"
            | "percent"
            | "plus"
            | "add"
            | "each"
            | "than"
            | "as"
            | "of"
            | "remaining"
            | "total"
            | "combined"
            | "together"
            | "double"
            | "triple"
            | "between"
            | "same"
            | "difference"
            | "%"
    )
}
fn stop(w: &str) -> bool {
    matches!(w, "." | "?" | "!" | ";" | ",")
}
fn word<'a>(t: &'a [Token<'_>], i: isize) -> &'a str {
    usize::try_from(i)
        .ok()
        .and_then(|i| t.get(i))
        .map_or("<b>", |x| x.low.as_str())
}
fn shape(t: &[Token<'_>], i: isize) -> &'static str {
    let Some(x) = usize::try_from(i).ok().and_then(|i| t.get(i)) else {
        return "boundary";
    };
    if x.raw.chars().any(|c| c.is_ascii_digit()) {
        "number"
    } else if x.raw.chars().next().is_some_and(char::is_uppercase) {
        "capital"
    } else if x.raw.chars().next().is_some_and(char::is_alphabetic) {
        "word"
    } else {
        "punct"
    }
}
fn py_bool(x: bool) -> &'static str {
    if x {
        "True"
    } else {
        "False"
    }
}
fn bucket(n: usize) -> usize {
    n.min(5)
}
#[derive(Debug)]
struct Candidate {
    span: ByteSpan,
    base: i32,
    features: BTreeSet<String>,
}
fn candidates(s: &str) -> Result<Vec<Candidate>, SpanError> {
    let t = tokenize(s)?;
    let n = t.len();
    let mut out = Vec::new();
    for i in 0..n {
        if stop(&t[i].low) {
            continue;
        }
        for j in i + 1..=(i + MAX_SPAN_TOKENS).min(n) {
            if stop(&t[j - 1].low) {
                break;
            }
            let before = (i.saturating_sub(8)..i).rev().find(|&q| cue(&t[q].low));
            let after = (j..(j + 8).min(n)).find(|&q| cue(&t[q].low));
            let inside: Vec<_> = (i..j).filter(|&q| cue(&t[q].low)).collect();
            let dist = before
                .map_or(9, |q| i - q)
                .min(after.map_or(9, |q| q - j + 1))
                .min(if inside.is_empty() { 9 } else { 0 });
            let a = i as isize;
            let b = j as isize;
            let mut f = BTreeSet::from([
                "bias".to_owned(),
                format!("length:{}", j - i),
                format!("shape_first:{}", shape(&t, a)),
                format!("shape_last:{}", shape(&t, b - 1)),
                format!("start:{}", py_bool(i == 0 || stop(word(&t, a - 1)))),
                format!("end:{}", py_bool(j == n || stop(word(&t, b)))),
                format!("dist:{}", bucket(dist)),
                format!("inside_cue:{}", py_bool(!inside.is_empty())),
                format!(
                    "number:{}",
                    py_bool((i..j).any(|q| shape(&t, q as isize) == "number"))
                ),
                format!(
                    "capital:{}",
                    py_bool((i..j).any(|q| shape(&t, q as isize) == "capital"))
                ),
            ]);
            for off in -2..=2 {
                if off < 0 {
                    f.insert(format!("before{off}:{}", word(&t, a + off)));
                    f.insert(format!("beforeS{off}:{}", shape(&t, a + off)));
                } else {
                    f.insert(format!("after{off}:{}", word(&t, b - 1 + off)));
                    f.insert(format!("afterS{off}:{}", shape(&t, b - 1 + off)));
                }
            }
            f.insert(format!("first:{}", t[i].low));
            f.insert(format!("last:{}", t[j - 1].low));
            for x in &t[i..j] {
                f.insert(format!("contains:{}", x.low));
            }
            if let Some(q) = before {
                f.insert(format!("left_cue:{}", t[q].low));
                f.insert(format!("left_distance:{}", bucket(i - q)));
            }
            if let Some(q) = after {
                f.insert(format!("right_cue:{}", t[q].low));
                f.insert(format!("right_distance:{}", bucket(q - j + 1)));
            }
            for q in inside {
                f.insert(format!("cue:{}", t[q].low));
            }
            out.push(Candidate {
                span: ByteSpan {
                    start: t[i].span.start,
                    end: t[j - 1].span.end,
                },
                base: -10 * (dist as i32) - (j - i) as i32,
                features: f,
            });
        }
    }
    Ok(out)
}
/// Goal-specific binary observations; the candidate lattice and source
/// coordinates are unchanged. These are learned clues, never semantic rules.
fn goal_marker(w: &str) -> bool {
    matches!(
        w,
        "how" | "what" | "what's" | "what’s" | "which" | "calculate" | "find" | "determine"
    )
}
fn auxiliary(w: &str) -> bool {
    matches!(
        w,
        "is" | "are"
            | "was"
            | "were"
            | "do"
            | "does"
            | "did"
            | "will"
            | "would"
            | "can"
            | "could"
            | "should"
            | "has"
            | "have"
            | "had"
    )
}
fn pronoun(w: &str) -> bool {
    matches!(
        w,
        "he" | "she"
            | "they"
            | "it"
            | "you"
            | "we"
            | "i"
            | "his"
            | "her"
            | "their"
            | "its"
            | "them"
            | "him"
    )
}
fn rel(i: usize, j: usize) -> String {
    format!(
        "{}:{}",
        if i < j {
            "before"
        } else if i == j {
            "at"
        } else {
            "after"
        },
        i.abs_diff(j).min(8)
    )
}
fn goal_candidates(s: &str) -> Result<Vec<Candidate>, SpanError> {
    let t = tokenize(s)?;
    let mut cs = candidates(s)?;
    let q = t.iter().rposition(|x| goal_marker(&x.low));
    let aux = q.and_then(|i| (i + 1..t.len()).find(|&j| auxiliary(&t[j].low)));
    for c in &mut cs {
        let i = t
            .binary_search_by_key(&c.span.start, |x| x.span.start)
            .map_err(|_| SpanError::InvalidEvidence)?;
        let j = t
            .binary_search_by_key(&c.span.end, |x| x.span.end)
            .map_err(|_| SpanError::InvalidEvidence)?
            + 1;
        if let Some(q) = q {
            c.features.insert(format!("goal:marker:{}", t[q].low));
            c.features.insert(format!("goal:start:{}", rel(i, q)));
            c.features.insert(format!("goal:end:{}", rel(j, q)));
            c.features
                .insert(format!("goal:contains_marker:{}", py_bool(i <= q && q < j)));
            c.features
                .insert(format!("goal:before_query:{}", py_bool(j <= q)));
            c.features.insert(format!(
                "goal:query_shape:{}:{}",
                rel(i, q),
                shape(&t, i as isize)
            ));
        }
        if let Some(a) = aux {
            c.features.insert(format!("goal:aux_start:{}", rel(i, a)));
            c.features.insert(format!("goal:aux_end:{}", rel(j, a)));
            c.features.insert(format!("goal:aux_word:{}", t[a].low));
            c.features.insert(format!(
                "goal:aux_shape:{}:{}",
                rel(i, a),
                shape(&t, i as isize)
            ));
        }
        c.features.insert(format!(
            "goal:pronoun:{}",
            py_bool(t[i..j].iter().any(|x| pronoun(&x.low)))
        ));
        c.features.insert(format!(
            "goal:possessive:{}",
            py_bool(
                t[i..j]
                    .iter()
                    .any(|x| x.low.ends_with("'s") || x.low.ends_with("’s"))
            )
        ));
        c.features.insert(format!(
            "goal:after_comma:{}",
            py_bool(t[..i].iter().any(|x| x.low == ","))
        ));
        c.features.insert(format!(
            "goal:before_comma:{}",
            py_bool(t[j..].iter().any(|x| x.low == ","))
        ));
        c.features.insert(format!(
            "goal:initial_preposition:{}",
            py_bool(matches!(
                t[i].low.as_str(),
                "of" | "in" | "at" | "to" | "for" | "from" | "by"
            ))
        ));
    }
    Ok(cs)
}
#[derive(Debug)]
struct Row {
    span: ByteSpan,
    gold: bool,
    base: i32,
    f: Vec<usize>,
}
fn encoded(c: &Candidate, vocab: &BTreeMap<String, usize>) -> Vec<usize> {
    let mut ids: Vec<_> = c
        .features
        .iter()
        .filter_map(|x| vocab.get(x).copied())
        .collect();
    ids.sort_unstable();
    ids
}
fn score(w: &[i32], f: &[usize]) -> i64 {
    f.iter().map(|&i| i64::from(w[i])).sum()
}
fn mix(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58476d1ce4e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}
impl SpanLearner {
    /// Fit exclusively on caller-provided annotations. Unknown evidence is not
    /// assumed false; competing spans are only negative for this ranking task.
    pub fn fit(lessons: &[SpanLesson<'_>]) -> Result<Self, SpanError> {
        Self::fit_profile(lessons, false)
    }
    /// Separate goal-slot fit; no change to the relation-span model.
    pub fn fit_goal(lessons: &[SpanLesson<'_>]) -> Result<Self, SpanError> {
        if lessons.iter().any(|l| !l.question) {
            return Err(SpanError::InvalidEvidence);
        }
        Self::fit_profile(lessons, true)
    }
    fn fit_profile(lessons: &[SpanLesson<'_>], goal_profile: bool) -> Result<Self, SpanError> {
        if lessons.is_empty() {
            return Err(SpanError::EmptyFit);
        }
        if lessons.len() > MAX_PARTS {
            return Err(SpanError::Budget);
        }
        let mut vocab = BTreeMap::new();
        let mut groups = BTreeMap::new();
        let mut total = 0usize;
        let mut annotated = 0usize;
        let mut missing = 0usize;
        let mut fit_support = [0usize; 4];
        for l in lessons {
            if groups.contains_key(&(l.document, l.question, 0)) {
                return Err(SpanError::DuplicatePart);
            }
            for a in l.anchors.iter().flatten() {
                if a.start >= a.end || l.text.get(a.start..a.end).is_none() {
                    return Err(SpanError::InvalidEvidence);
                }
            }
            let cs = if goal_profile {
                goal_candidates(l.text)?
            } else {
                candidates(l.text)?
            };
            total = total.checked_add(cs.len() * 4).ok_or(SpanError::Budget)?;
            if total > MAX_TOTAL_CANDIDATES {
                return Err(SpanError::Budget);
            }
            for c in &cs {
                for f in &c.features {
                    let n = vocab.len();
                    vocab.entry(f.clone()).or_insert(n);
                    if vocab.len() > MAX_FEATURES {
                        return Err(SpanError::Budget);
                    }
                }
            }
            for (field, anchors) in l.anchors.iter().enumerate() {
                let anchors: BTreeSet<_> = anchors.iter().copied().collect();
                annotated = annotated
                    .checked_add(anchors.len())
                    .ok_or(SpanError::Budget)?;
                if annotated > MAX_ANNOTATED_ANCHORS {
                    return Err(SpanError::Budget);
                }
                let present = anchors
                    .iter()
                    .filter(|a| cs.iter().any(|c| c.span == **a))
                    .count();
                missing += anchors.len() - present;
                fit_support[field] += present;
                let rows: Vec<_> = cs
                    .iter()
                    .map(|c| Row {
                        span: c.span,
                        gold: anchors.contains(&c.span),
                        base: c.base,
                        f: encoded(c, &vocab),
                    })
                    .collect();
                groups.insert((l.document, l.question, field), rows);
            }
        }
        let mut model = Self {
            goal_profile,
            w: std::array::from_fn(|_| vec![0; vocab.len()]),
            vocab,
            fit_pairs: 0,
            updates: 0,
            unrepresentable_anchors: missing,
            fit_support,
        };
        for e in 0..EPOCHS {
            for (&(doc, question, field), rows) in &groups {
                for p in rows.iter().filter(|x| x.gold) {
                    let mut negatives: Vec<_> = rows.iter().filter(|x| !x.gold).collect();
                    negatives.sort_by_key(|x| {
                        (
                            x.span.start.abs_diff(p.span.start) + x.span.end.abs_diff(p.span.end),
                            x.span,
                        )
                    });
                    let hard: Vec<_> = negatives.iter().take(NEG / 2).copied().collect();
                    negatives.sort_by_key(|x| {
                        mix((doc as u64) << 32
                            ^ (x.span.start as u64) << 16
                            ^ x.span.end as u64
                            ^ (e as u64) << 48
                            ^ (field as u64) << 56
                            ^ u64::from(question))
                    });
                    let mut used = BTreeSet::new();
                    for n in hard
                        .into_iter()
                        .chain(negatives)
                        .filter(|n| used.insert(n.span))
                        .take(NEG)
                    {
                        model.fit_pairs += 1;
                        if score(&model.w[field], &p.f) <= score(&model.w[field], &n.f) {
                            model.updates += 1;
                            for &i in &p.f {
                                model.w[field][i] += 1;
                            }
                            for &i in &n.f {
                                model.w[field][i] -= 1;
                            }
                        }
                    }
                }
            }
        }
        if model.fit_pairs == 0 || model.updates == 0 {
            return Err(SpanError::EmptyFit);
        }
        Ok(model)
    }
    /// No label, numeric result, or expected relation provided at inference.
    pub fn propose(&self, text: &str, learned: bool) -> Result<Vec<SpanProposal>, SpanError> {
        let cs = if self.goal_profile {
            goal_candidates(text)?
        } else {
            candidates(text)?
        };
        let rows: Vec<_> = cs
            .iter()
            .map(|c| Row {
                span: c.span,
                gold: false,
                base: c.base,
                f: encoded(c, &self.vocab),
            })
            .collect();
        let mut out = Vec::new();
        for (field, weights) in self.w.iter().enumerate() {
            let mut ranked: Vec<_> = rows
                .iter()
                .map(|r| {
                    (
                        r,
                        if learned {
                            score(weights, &r.f)
                        } else {
                            i64::from(r.base)
                        },
                    )
                })
                .collect();
            ranked.sort_by_key(|(r, s)| (std::cmp::Reverse(*s), std::cmp::Reverse(r.base), r.span));
            out.extend(ranked.into_iter().take(CAP).map(|(r, s)| SpanProposal {
                field,
                span: r.span,
                score: s,
                admissible: false,
            }));
        }
        Ok(out)
    }
    pub fn feature_count(&self) -> usize {
        self.vocab.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(start: usize, end: usize) -> ByteSpan {
        ByteSpan { start, end }
    }
    #[test]
    fn exact_utf8_and_punctuation() {
        let text = "Ada a 3,5 billes; Béa a deux fois plus.";
        let c = candidates(text).unwrap();
        assert!(c.iter().any(|x| &text[x.span.start..x.span.end] == "Béa"));
        assert!(c.iter().any(|x| &text[x.span.start..x.span.end] == "3,5"));
        assert!(!c
            .iter()
            .any(|x| text[x.span.start..x.span.end].contains(';')));
    }
    #[test]
    fn rejects_invalid_and_duplicate_evidence() {
        let x = SpanLesson {
            document: 1,
            question: false,
            text: "Éva has twice as many as Ada",
            anchors: [vec![s(1, 3)], vec![], vec![], vec![]],
        };
        assert_eq!(
            SpanLearner::fit(&[x]).unwrap_err(),
            SpanError::InvalidEvidence
        );
        let x = SpanLesson {
            document: 1,
            question: false,
            text: "Ada has twice as many as Bea",
            anchors: [vec![s(0, 3)], vec![], vec![], vec![]],
        };
        assert_eq!(
            SpanLearner::fit(&[x.clone(), x]).unwrap_err(),
            SpanError::DuplicatePart
        );
    }
    #[test]
    fn training_is_not_admission_and_budget_fails_closed() {
        let x = SpanLesson {
            document: 1,
            question: false,
            text: "Ada has twice as many as Bea",
            anchors: [vec![s(0, 3)], vec![s(25, 28)], vec![s(8, 13)], vec![]],
        };
        let m = SpanLearner::fit(&[x]).unwrap();
        assert!(m.fit_pairs > 0 && m.feature_count() > 0);
        let text = "Bea has twice as many as Ada";
        let result = m.propose(text, true).unwrap();
        assert!(!result.is_empty() && result.len() <= 48);
        assert!(result
            .iter()
            .all(|r| !r.admissible && text.get(r.span.start..r.span.end).is_some()));
        assert_eq!(
            m.propose(&"a ".repeat(600), true).unwrap_err(),
            SpanError::Budget
        );
    }
    #[test]
    fn goal_profile_never_changes_span_lattice_or_admission() {
        let text = "If Ada had 4 washers, how many washers did Bea have?";
        let raw = candidates(text).unwrap();
        let profile = goal_candidates(text).unwrap();
        assert_eq!(raw.len(), profile.len());
        for (a, b) in raw.iter().zip(profile.iter()) {
            assert_eq!(a.span, b.span);
            assert_eq!(a.base, b.base);
            assert!(a.features.is_subset(&b.features));
        }
        let lesson = SpanLesson {
            document: 1,
            question: true,
            text,
            anchors: [vec![s(22, 30)], vec![], vec![], vec![]],
        };
        let a = SpanLearner::fit(std::slice::from_ref(&lesson)).unwrap();
        let b = SpanLearner::fit_goal(std::slice::from_ref(&lesson)).unwrap();
        assert_eq!(
            a.propose(text, false).unwrap(),
            b.propose(text, false).unwrap()
        );
        assert!(b.propose(text, true).unwrap().iter().all(|p| !p.admissible));
        let bad = SpanLesson {
            question: false,
            ..lesson
        };
        assert_eq!(
            SpanLearner::fit_goal(&[bad]).unwrap_err(),
            SpanError::InvalidEvidence
        );
    }
}
