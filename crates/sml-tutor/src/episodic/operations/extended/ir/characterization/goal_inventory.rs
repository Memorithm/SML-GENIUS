//! Question-target alternatives with exact source links. No unique owner or
//! target is forced merely by a matched word. Lemma matches are hypotheses.
use super::super::super::units::Unit;
use super::super::{Source, Span};
use super::grounded_problem::ScalarInventory;
use crate::episodic::text::tokenize;
use serde::Serialize;
const MAX_LINKS: usize = 256;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalRole {
    Owner,
    Item,
    Unit,
    Temporal,
    Qualifier,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Match {
    ExactText,
    Lemma,
    ExplicitQuestion,
}
#[derive(Debug, Serialize)]
pub struct GoalMention {
    pub role: GoalRole,
    pub question: Span,
    pub source: Option<Span>,
    pub match_kind: Match,
    pub unit_kind: Option<&'static str>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReferentKind {
    ExactCapitalizedMention,
    UnlinkedExplicitName,
    QuestionAntecedentCandidate,
    UnresolvedPronoun,
    AntecedentCandidate,
}
#[derive(Debug, Serialize)]
pub struct Referent {
    pub question: Span,
    pub source: Option<Span>,
    pub kind: ReferentKind,
    pub semantic_verified: bool,
}
#[derive(Debug, Serialize)]
pub struct GoalInventory {
    pub mentions: Vec<GoalMention>,
    pub truncated: bool,
    pub referents: Vec<Referent>,
    pub referents_truncated: bool,
}
fn raw(s: Span, p: &str) -> Option<&str> {
    if s.source == Source::Passage {
        p.get(s.start..s.end)
    } else {
        None
    }
}
fn lexical(a: &str, b: &str) -> Option<Match> {
    if a.eq_ignore_ascii_case(b) || a.to_lowercase() == b.to_lowercase() {
        return Some(Match::ExactText);
    }
    let at = tokenize(a);
    let bt = tokenize(b);
    if at.len() == 1 && bt.len() == 1 && at[0].lemma == bt[0].lemma {
        Some(Match::Lemma)
    } else {
        None
    }
}
pub fn suggest(q: &str, p: &str, s: &ScalarInventory) -> GoalInventory {
    let mut out = GoalInventory {
        mentions: vec![],
        truncated: false,
        referents: vec![],
        referents_truncated: false,
    };
    let mut add = |m: GoalMention| {
        if out.mentions.iter().any(|a| {
            a.role == m.role
                && a.question == m.question
                && a.source == m.source
                && a.unit_kind == m.unit_kind
        }) {
            return;
        }
        if out.mentions.len() >= MAX_LINKS {
            out.truncated = true;
            return;
        }
        out.mentions.push(m);
    };
    for t in tokenize(q) {
        if t.lower.chars().any(char::is_numeric) {
            continue;
        }
        let at = Span {
            source: Source::Question,
            start: t.lo,
            end: t.hi,
        };
        if t.lower.chars().count() > 1 {
            if let Some(u) = Unit::from(&t.lower) {
                add(GoalMention {
                    role: GoalRole::Unit,
                    question: at,
                    source: None,
                    match_kind: Match::ExplicitQuestion,
                    unit_kind: Some(u.kind),
                });
            }
        }
        for c in &s.candidates {
            for (role, sp) in [
                (GoalRole::Owner, c.observation.subject),
                (GoalRole::Owner, c.observation.counterparty),
                (GoalRole::Item, c.observation.item),
            ] {
                let Some(e) = sp else { continue };
                let Some(v) = raw(e, p) else { continue };
                let Some(kind) = lexical(&t.lower, v) else {
                    continue;
                };
                add(GoalMention {
                    role,
                    question: at,
                    source: Some(e),
                    match_kind: kind,
                    unit_kind: None,
                });
            }
        }
    }
    for &sp in &s.target.temporal {
        if sp.source == Source::Question {
            add(GoalMention {
                role: GoalRole::Temporal,
                question: sp,
                source: None,
                match_kind: Match::ExplicitQuestion,
                unit_kind: None,
            })
        }
    }
    for &sp in &s.target.qualifications {
        if sp.source == Source::Question {
            add(GoalMention {
                role: GoalRole::Qualifier,
                question: sp,
                source: None,
                match_kind: Match::ExplicitQuestion,
                unit_kind: None,
            })
        }
    }
    let qt = tokenize(q);
    let pt = tokenize(p);
    let span = |t: &crate::episodic::text::Token, source| Span {
        source,
        start: t.lo,
        end: t.hi,
    };
    // Capitalization supplies a possible referent, never an identity proof.
    fn candidate_name(t: &crate::episodic::text::Token, original: &str) -> bool {
        t.capital
            && !matches!(
                t.lower.as_str(),
                "how"
                    | "what"
                    | "which"
                    | "who"
                    | "during"
                    | "from"
                    | "for"
                    | "there"
                    | "each"
                    | "every"
                    | "when"
                    | "where"
                    | "combien"
                    | "quel"
                    | "quelle"
            )
            && super::relation_frames::looks_named(&original[t.lo..t.hi])
    }
    let candidates: Vec<_> = pt.iter().filter(|t| candidate_name(t, p)).collect();
    'outer: for t in &qt {
        let question = span(t, Source::Question);
        let pronoun = matches!(
            t.lower.as_str(),
            "he" | "she"
                | "him"
                | "her"
                | "his"
                | "they"
                | "them"
                | "their"
                | "it"
                | "its"
                | "il"
                | "elle"
                | "ils"
                | "elles"
                | "lui"
                | "son"
                | "sa"
                | "leur"
        );
        let exact = candidate_name(t, q);
        if !exact && !pronoun {
            continue;
        }
        if pronoun {
            if out.referents.len() >= MAX_LINKS {
                out.referents_truncated = true;
                break;
            }
            out.referents.push(Referent {
                question,
                source: None,
                kind: ReferentKind::UnresolvedPronoun,
                semantic_verified: false,
            });
        }
        // Preserve a name stated only in the question. A missing passage
        // match is not evidence that the referent does not exist.
        if exact && !candidates.iter().any(|source| t.lower == source.lower) {
            if out.referents.len() >= MAX_LINKS {
                out.referents_truncated = true;
                break;
            }
            out.referents.push(Referent {
                question,
                source: None,
                kind: ReferentKind::UnlinkedExplicitName,
                semantic_verified: false,
            });
            for earlier in qt.iter().filter(|u| u.lo < t.lo && u.lower == t.lower) {
                if out.referents.len() >= MAX_LINKS {
                    out.referents_truncated = true;
                    break 'outer;
                }
                out.referents.push(Referent {
                    question,
                    source: Some(span(earlier, Source::Question)),
                    kind: ReferentKind::QuestionAntecedentCandidate,
                    semantic_verified: false,
                });
            }
        }
        for source in &candidates {
            if exact && t.lower != source.lower {
                continue;
            }
            if out.referents.len() >= MAX_LINKS {
                out.referents_truncated = true;
                break 'outer;
            }
            out.referents.push(Referent {
                question,
                source: Some(span(source, Source::Passage)),
                kind: if pronoun {
                    ReferentKind::AntecedentCandidate
                } else {
                    ReferentKind::ExactCapitalizedMention
                },
                semantic_verified: false,
            });
        }
    }
    out
}
