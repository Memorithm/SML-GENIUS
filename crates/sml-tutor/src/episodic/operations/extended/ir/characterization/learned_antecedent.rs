//! Source-linked antecedent retrieval. A proposed mention is not a resolved
//! entity. No gender is inferred from names, and ambiguous / non-individual
//! reference annotations are not used as negative examples.
use crate::episodic::text::{tokenize, Token};
use serde::Serialize;
use sml_core::tutor::hash::Digest;
use std::collections::{BTreeMap, BTreeSet};

type Span = [usize; 2];
const MAX_TEXT: usize = 4096;
const MAX_TOKENS: usize = 512;
const MAX_CANDIDATES: usize = 2048;
const MAX_FIT: usize = 128;
const MAX_NEG: usize = 48;
const MAX_KEEP: usize = 12;
const FEATURES: usize = 32;
const TERMS: usize = 1 + FEATURES + FEATURES * (FEATURES - 1) / 2;

#[derive(Clone, Debug)]
pub struct Lesson<'a> {
    pub document: usize,
    pub source: &'a str,
    pub reference: Span,
    pub antecedents: &'a [Span],
}
#[derive(Clone, Copy, Debug)]
struct Candidate {
    span: Span,
    mask: u32,
    baseline: i64,
}
#[derive(Debug, Serialize)]
pub struct Proposal {
    pub span: Span,
    pub score: i64,
    pub admissible: bool,
}
#[derive(Debug, Serialize)]
pub struct Report {
    pub source_sha256: String,
    pub reference: Span,
    pub candidate_count: usize,
    pub score_terms: usize,
    pub baseline: Vec<Proposal>,
    pub learned: Vec<Proposal>,
    pub candidates: Vec<Span>,
    pub admissible: bool,
}
#[derive(Debug, Serialize)]
pub struct Fit {
    pub documents: usize,
    pub representable: usize,
    pub pairs: usize,
    pub updates: usize,
    pub profile_collisions: usize,
    pub unavoidable_errors: usize,
}
pub struct Learner {
    weights: Vec<i32>,
    pub fit: Fit,
}
fn valid(text: &str, s: Span) -> bool {
    s[0] < s[1] && text.get(s[0]..s[1]).is_some()
}
fn overlaps(a: Span, b: Span) -> bool {
    a[0] < b[1] && b[0] < a[1]
}
fn pronoun(s: &str) -> bool {
    matches!(
        s,
        "he" | "she"
            | "him"
            | "her"
            | "his"
            | "they"
            | "them"
            | "their"
            | "it"
            | "its"
            | "i"
            | "me"
            | "my"
            | "we"
            | "us"
            | "our"
            | "you"
            | "your"
    )
}
fn possessive(s: &str) -> bool {
    matches!(s, "his" | "her" | "their" | "my" | "our" | "your" | "its")
}
fn auxiliary(s: &str) -> bool {
    matches!(
        s,
        "had"
            | "has"
            | "have"
            | "was"
            | "were"
            | "is"
            | "are"
            | "gave"
            | "gives"
            | "received"
            | "receives"
            | "bought"
            | "buys"
            | "gets"
            | "got"
            | "wanted"
            | "wants"
            | "spent"
            | "spends"
            | "sold"
            | "sells"
            | "donated"
            | "donates"
            | "went"
            | "goes"
            | "made"
            | "makes"
            | "paid"
            | "pays"
    )
}
fn capital(t: &Token, text: &str) -> bool {
    text[t.lo..t.hi]
        .chars()
        .next()
        .is_some_and(char::is_uppercase)
}
fn gap_ok(s: &str) -> bool {
    s.chars()
        .all(|c| c.is_whitespace() || matches!(c, '\'' | '’' | '-'))
}
fn boundary(s: &str) -> bool {
    s.contains('.') || s.contains('!') || s.contains('?') || s.contains(';') || s.contains('\n')
}
fn set(mask: &mut u32, bit: usize, yes: bool) {
    if yes {
        *mask |= 1u32 << bit;
    }
}
fn candidates(text: &str, reference: Span) -> Result<Vec<Candidate>, &'static str> {
    if text.len() > MAX_TEXT || !valid(text, reference) {
        return Err("source budget or evidence");
    }
    let raw = text.get(reference[0]..reference[1]).ok_or("reference")?;
    let reference_word = raw.to_lowercase();
    if !pronoun(&reference_word) {
        return Err("unsupported reference");
    }
    let ts = tokenize(text);
    if ts.len() > MAX_TOKENS {
        return Err("token budget");
    }
    if !ts.iter().any(|t| [t.lo, t.hi] == reference) {
        return Err("reference not an exact token");
    }
    let end = ts.partition_point(|t| t.hi <= reference[0]);
    let mut out = vec![];
    for i in 0..end {
        let first = &ts[i];
        if !text[first.lo..first.hi].chars().all(char::is_alphabetic) {
            continue;
        }
        let before = if i == 0 {
            ""
        } else {
            &text[ts[i - 1].hi..first.lo]
        };
        let sentence_start = i == 0 || boundary(before);
        for j in i..end.min(i + 4) {
            let last = &ts[j];
            if j > i && !gap_ok(&text[ts[j - 1].hi..last.lo]) {
                break;
            }
            if !text[last.lo..last.hi].chars().all(char::is_alphabetic) {
                break;
            }
            let span = [first.lo, last.hi];
            let phrase = &text[span[0]..span[1]];
            let cap = capital(first, text);
            let last_cap = capital(last, text);
            let len = j - i + 1;
            let prev = i.checked_sub(1).map(|k| &ts[k]);
            let next = ts.get(j + 1);
            let after = next.map_or("", |t| &text[last.hi..t.lo]);
            let between = &text[span[1]..reference[0]];
            let stops = between
                .chars()
                .filter(|c| matches!(c, '.' | '!' | '?' | ';'))
                .count();
            let dist = end - j - 1;
            let occurrences = ts[..end].iter().filter(|t| t.lower == first.lower).count();
            let mut mask = 0u32;
            set(&mut mask, 0, cap);
            set(&mut mask, 1, last_cap);
            set(&mut mask, 2, len == 1);
            set(&mut mask, 3, len == 2);
            set(&mut mask, 4, len >= 3);
            set(&mut mask, 5, sentence_start);
            set(&mut mask, 6, prev.is_some_and(|t| auxiliary(&t.lower)));
            set(&mut mask, 7, next.is_some_and(|t| auxiliary(&t.lower)));
            set(&mut mask, 8, stops == 0);
            set(&mut mask, 9, stops == 1);
            set(&mut mask, 10, stops >= 2);
            set(&mut mask, 11, dist <= 3);
            set(&mut mask, 12, dist <= 8);
            set(&mut mask, 13, dist <= 20);
            set(&mut mask, 14, dist > 40);
            set(&mut mask, 15, occurrences >= 2);
            set(&mut mask, 16, occurrences >= 3);
            set(&mut mask, 17, pronoun(&first.lower));
            set(&mut mask, 18, possessive(&first.lower));
            set(&mut mask, 19, phrase.contains('\'') || phrase.contains('’'));
            set(&mut mask, 20, after.contains('\'') || after.contains('’'));
            set(
                &mut mask,
                21,
                phrase
                    .split_whitespace()
                    .any(|w| w.eq_ignore_ascii_case("and")),
            );
            set(
                &mut mask,
                22,
                prev.is_some_and(|t| matches!(t.lower.as_str(), "to" | "from" | "for" | "with")),
            );
            set(
                &mut mask,
                23,
                next.is_some_and(|t| matches!(t.lower.as_str(), "to" | "from" | "for" | "with")),
            );
            set(
                &mut mask,
                24,
                matches!(first.lower.as_str(), "the" | "a" | "an"),
            );
            set(
                &mut mask,
                25,
                matches!(reference_word.as_str(), "his" | "her" | "their" | "its"),
            );
            set(
                &mut mask,
                26,
                matches!(reference_word.as_str(), "him" | "her" | "them" | "it"),
            );
            set(
                &mut mask,
                27,
                matches!(reference_word.as_str(), "they" | "them" | "their"),
            );
            set(&mut mask, 28, prev.is_some_and(|t| t.lower == "and"));
            set(&mut mask, 29, next.is_some_and(|t| t.lower == "and"));
            set(
                &mut mask,
                30,
                phrase
                    .split_whitespace()
                    .all(|w| w.chars().next().is_some_and(char::is_uppercase)),
            );
            set(&mut mask, 31, phrase.chars().count() <= 3);
            // Recency plus a surface capital preference is a cheap prior,
            // not a resolved identity or a gender classifier.
            let baseline = i64::from(cap) * 32 + i64::from(len == 1) * 8 - dist.min(512) as i64;
            out.push(Candidate {
                span,
                mask,
                baseline,
            });
            if out.len() > MAX_CANDIDATES {
                return Err("candidate budget");
            }
        }
    }
    Ok(out)
}
fn active(mask: u32) -> Vec<usize> {
    let mut ids = vec![0];
    for i in 0..FEATURES {
        if mask & (1 << i) != 0 {
            ids.push(1 + i);
        }
    }
    let mut k = 1 + FEATURES;
    for i in 0..FEATURES {
        for j in i + 1..FEATURES {
            if mask & (1 << i) != 0 && mask & (1 << j) != 0 {
                ids.push(k);
            }
            k += 1;
        }
    }
    ids
}
fn score(w: &[i32], ids: &[usize]) -> i64 {
    ids.iter().map(|&i| i64::from(w[i])).sum()
}
impl Learner {
    pub fn fit(lessons: &[Lesson<'_>]) -> Result<Self, &'static str> {
        if lessons.is_empty() || lessons.len() > MAX_FIT {
            return Err("fit budget");
        }
        let mut seen = BTreeSet::new();
        let mut pairs = vec![];
        let mut profiles = BTreeMap::<u32, [usize; 2]>::new();
        let mut representable = 0;
        for l in lessons {
            if !seen.insert(l.document)
                || l.antecedents.is_empty()
                || l.antecedents
                    .iter()
                    .any(|&a| !valid(l.source, a) || a[1] > l.reference[0])
            {
                return Err("invalid fit evidence");
            }
            let gold: BTreeSet<_> = l.antecedents.iter().copied().collect();
            let cs = candidates(l.source, l.reference)?;
            let pos: Vec<_> = cs.iter().filter(|c| gold.contains(&c.span)).collect();
            if pos.is_empty() {
                continue;
            }
            representable += 1;
            let mut neg: Vec<_> = cs
                .iter()
                .filter(|c| !gold.iter().any(|&g| overlaps(g, c.span)))
                .collect();
            neg.sort_by(|a, b| {
                b.baseline
                    .cmp(&a.baseline)
                    .then_with(|| a.span.cmp(&b.span))
            });
            for p in pos {
                profiles.entry(p.mask).or_default()[1] += 1;
                for n in neg.iter().take(MAX_NEG) {
                    profiles.entry(n.mask).or_default()[0] += 1;
                    pairs.push((active(p.mask), active(n.mask)));
                }
            }
        }
        if pairs.is_empty() {
            return Err("no fit pairs");
        }
        let mut weights = vec![0i32; TERMS];
        let mut updates = 0;
        for _ in 0..8 {
            for (p, n) in &pairs {
                if score(&weights, p) <= score(&weights, n) {
                    for &i in p {
                        weights[i] += 1;
                    }
                    for &i in n {
                        weights[i] -= 1;
                    }
                    updates += 1;
                }
            }
        }
        let profile_collisions = profiles.values().filter(|v| v[0] > 0 && v[1] > 0).count();
        let unavoidable_errors = profiles.values().map(|v| v[0].min(v[1])).sum();
        Ok(Self {
            weights,
            fit: Fit {
                documents: seen.len(),
                representable,
                pairs: pairs.len(),
                updates,
                profile_collisions,
                unavoidable_errors,
            },
        })
    }
    pub fn rank(&self, text: &str, reference: Span) -> Result<Report, &'static str> {
        let cs = candidates(text, reference)?;
        let mut score_terms = 0;
        let mut base: Vec<_> = cs.iter().map(|c| (c.span, c.baseline)).collect();
        let mut learned: Vec<_> = cs
            .iter()
            .map(|c| {
                let ids = active(c.mask);
                score_terms += ids.len();
                (c.span, score(&self.weights, &ids))
            })
            .collect();
        let order = |a: &(Span, i64), b: &(Span, i64)| {
            b.1.cmp(&a.1)
                .then_with(|| b.0[1].cmp(&a.0[1]))
                .then_with(|| a.0.cmp(&b.0))
        };
        base.sort_by(order);
        learned.sort_by(order);
        let pack = |v: Vec<(Span, i64)>| {
            v.into_iter()
                .take(MAX_KEEP)
                .map(|(span, score)| Proposal {
                    span,
                    score,
                    admissible: false,
                })
                .collect()
        };
        Ok(Report {
            source_sha256: Digest::of(text.as_bytes()).to_hex(),
            reference,
            candidate_count: cs.len(),
            score_terms,
            baseline: pack(base),
            learned: pack(learned),
            candidates: cs.iter().map(|c| c.span).collect(),
            admissible: false,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_ordered_prefix_and_possessive_mentions() {
        let text = "Max's mom gave him 7 coins.";
        let cs = candidates(text, [15, 18]).unwrap();
        assert!(cs.iter().any(|x| x.span == [0, 3]));
        assert!(cs.iter().any(|x| x.span == [0, 9]));
        assert!(cs.iter().all(|x| x.span[1] <= 15));
        assert!(candidates(text, [14, 18]).is_err());
    }
    #[test]
    fn bounded_learner_never_admits_reference() {
        let a = "Ada had 5 rings. She gave them away.";
        let b = "Bea had 7 books. She gives one away.";
        let l = Lesson {
            document: 1,
            source: a,
            reference: [17, 20],
            antecedents: &[[0, 3]],
        };
        let m = Learner::fit(std::slice::from_ref(&l)).unwrap();
        assert!(Learner::fit(&[l.clone(), l]).is_err());
        let r = m.rank(b, [17, 20]).unwrap();
        assert!(!r.admissible && r.baseline.iter().chain(&r.learned).all(|p| !p.admissible));
        assert_eq!(r.baseline.len(), r.learned.len());
    }
}
