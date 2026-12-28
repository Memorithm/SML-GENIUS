//! One lexical relevance margin plus a separate unambiguous vote for
//! cardinality vs per-unit role. No magnitude, answer or absolute index.
use super::{raw, Digest, Mention, Plan, Refusal, Role, Source, Span};
use crate::episodic::text::{self, Token};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lesson {
    question: String,
    passage: String,
    labels: Vec<(String, usize, usize, Label)>,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Label {
    Keep,
    Skip,
    Base,
    Rate,
}

#[derive(Debug)]
pub struct Model {
    pub(super) training: String,
    pub(super) identity: String,
    roles: BTreeMap<String, BTreeSet<Role>>,
    weights: BTreeMap<String, i64>,
}

struct Local {
    number: Span,
    left: [Option<Span>; 2],
    right: Option<Span>,
    features: Vec<String>,
}

fn at(source: Source, t: &Token) -> Span {
    Span {
        source,
        start: t.lo,
        end: t.hi,
    }
}
fn word(t: &Token) -> bool {
    t.lower.len() <= 64 && t.lower.chars().all(char::is_alphabetic)
}

// Digit positions are hypotheses. Fractions have two components here.
// The execution witness below accepts complete unsigned decimal integers only.
fn extract(q: &str, p: &str) -> Result<(Option<Span>, Vec<Local>), Refusal> {
    super::super::super::source_bounds(q, p).map_err(|_| Refusal::Source)?;
    let qt = text::tokenize(q);
    let mut targets = qt.windows(3).filter(|a| {
        matches!(
            (a[0].lower.as_str(), a[1].lower.as_str()),
            ("how", "many") | ("combien", "de")
        ) && word(&a[2])
    });
    let target = targets.next().map(|x| at(Source::Question, &x[2]));
    let target = target.filter(|_| targets.next().is_none());
    let mut rows = vec![];
    let pt = text::tokenize(p);
    for (source, s, toks, other) in [
        (Source::Passage, p, &pt, &qt),
        (Source::Question, q, &qt, &pt),
    ] {
        let bytes = s.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            let start = i;
            i += 1;
            if !bytes[start].is_ascii_digit() {
                continue;
            }
            if rows.len() >= 64 {
                return Err(Refusal::Budget);
            }
            while i < bytes.len()
                && (bytes[i].is_ascii_digit()
                    || (matches!(bytes[i], b'.' | b',')
                        && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)))
            {
                i += 1;
            }
            let n = Span {
                source,
                start,
                end: i,
            };
            let before = &toks[..toks.partition_point(|t| t.hi <= start)];
            let after = &toks[toks.partition_point(|t| t.lo < i)..];
            let mut keys = vec!["bias".to_owned()];
            if source == Source::Question {
                keys.push("question".into());
            }
            let left = [before.last(), before.iter().rev().nth(1)];
            let right = [after.first(), after.get(1)];
            for (side, words) in [("l", left), ("r", right)] {
                for (j, m) in words.iter().enumerate() {
                    if let Some(t) = m.filter(|t| word(t)) {
                        // Capitalized sentence-initial words remain available.
                        if !t.capital || t.lo == 0 || s[..t.lo].trim_end().ends_with('.') {
                            keys.push(format!("{side}{j}:{}", t.lower));
                        }
                        if other.iter().any(|u| u.lemma == t.lemma) {
                            keys.push(format!("shared-{side}{j}"));
                        }
                    }
                }
            }
            if s[..start].ends_with(['$', '€', '£']) {
                keys.push("money".into());
            }
            if s[i..].starts_with('%') {
                keys.push("percent".into());
            }
            if s[i..].starts_with('.') {
                keys.push("stop".into());
            }
            if let Some(t) = target {
                if right[0].is_some_and(|x| x.lower == q[t.start..t.end].to_lowercase()) {
                    keys.push("target".into());
                }
                if source == Source::Question && i <= t.start {
                    keys.push("condition".into());
                }
            }
            rows.push(Local {
                number: n,
                left: left.map(|t| t.filter(|w| word(w)).map(|w| at(source, w))),
                right: right[0].filter(|t| word(t)).map(|t| at(source, t)),
                features: keys,
            });
        }
    }
    if rows.is_empty() {
        return Err(Refusal::Missing);
    }
    Ok((target, rows))
}

fn score(w: &BTreeMap<String, i64>, keys: &[String]) -> i64 {
    keys.iter().filter_map(|k| w.get(k)).sum()
}

impl Model {
    pub fn fit(data: &str) -> Result<Self, Refusal> {
        if data.len() > 4 << 20 {
            return Err(Refusal::Budget);
        }
        let mut roles = BTreeMap::<String, BTreeSet<Role>>::new();
        let mut seen = BTreeSet::new();
        let mut rows = Vec::new();
        let mut vocabulary = BTreeSet::new();
        for line in data.lines() {
            let Lesson {
                question: q,
                passage: p,
                labels,
            } = serde_json::from_str(line).map_err(|_| Refusal::Source)?;
            let (_, x) = extract(&q, &p)?;
            if labels.len() != x.len() {
                return Err(Refusal::Source);
            }
            if rows.len() + x.len() > 16384 {
                return Err(Refusal::Budget);
            }
            for (t, (src, a, b, label)) in x.into_iter().zip(labels) {
                let n = t.number;
                let origin = match n.source {
                    Source::Passage => "Passage",
                    Source::Question => "Question",
                };
                if src != origin || (a, b) != (n.start, n.end) {
                    return Err(Refusal::Source);
                }
                let role = match label {
                    Label::Rate => Some(Role::Rate),
                    Label::Base => Some(Role::Base),
                    _ => None,
                };
                if let Some(r) = role {
                    let v = raw(t.left[0].ok_or(Refusal::Source)?, &q, &p)?;
                    roles.entry(v.to_lowercase()).or_default().insert(r);
                }
                vocabulary.insert(label as u8);
                rows.push((
                    t.features,
                    if matches!(label, Label::Skip) {
                        -1i64
                    } else {
                        1
                    },
                ));
            }
            if !seen.insert((q, p)) {
                return Err(Refusal::Conflict);
            }
        }
        if vocabulary.len() != 4 {
            return Err(Refusal::Untrained);
        }
        let mut weights = BTreeMap::<String, i64>::new();
        let mut w = BTreeMap::<String, i64>::new();
        let mut remaining = 8 * rows.len() as i64;
        for _ in 0..8 {
            for (keys, y) in &rows {
                if score(&w, keys) * y <= 0 {
                    for k in keys {
                        *w.entry(k.clone()).or_default() += y;
                        *weights.entry(k.clone()).or_default() += y * remaining;
                    }
                }
                remaining -= 1;
            }
        }
        let image = serde_json::to_vec(&("sml.astra.bridge.v1", &weights, &roles))
            .map_err(|_| Refusal::Source)?;
        Ok(Self {
            training: Digest::of(data.as_bytes()).to_hex(),
            identity: Digest::of(&image).to_hex(),
            roles,
            weights,
        })
    }
    // A conflicting vote is not an absent vote.
    pub(super) fn has_vote(&self, predicate: &str) -> bool {
        self.roles.contains_key(&predicate.to_lowercase())
    }

    pub(super) fn observe(&self, q: &str, p: &str, d: &mut Plan) -> Result<(), Refusal> {
        let (target, entries) = extract(q, p)?;
        d.target = target;
        for t in entries {
            let role = t.left[0]
                .and_then(|sp| raw(sp, q, p).ok())
                .and_then(|v| self.roles.get(&v.to_lowercase()))
                .filter(|s| s.len() == 1)
                .and_then(|s| s.first().copied());
            d.mentions.push(Mention {
                number: t.number,
                before: t.left[0],
                input: t.left[1].filter(|_| role == Some(Role::Rate)),
                output: t.right,
                margin: score(&self.weights, &t.features),
                role,
            });
        }
        Ok(())
    }
}
