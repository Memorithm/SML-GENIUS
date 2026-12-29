//! Candidate positions only. Spans are offsets in the original UTF-8 bytes.
use super::{
    super::super::{localized, scan, Reading},
    Refusal, Source, Span,
};
use crate::episodic::text::Token;
use serde::Serialize;

#[derive(Default, Debug, Serialize)]
pub struct Target {
    pub question: Option<Span>,
    pub owner: Option<Span>,
    pub item: Option<Span>,
    pub temporal: Vec<Span>,
    pub quantifiers: Vec<Span>,
    pub qualifications: Vec<Span>,
}

#[derive(Debug, Serialize)]
pub struct Observation {
    pub number: Span,
    pub magnitude: String,
    pub unit_kind: Option<&'static str>,
    pub scale: Option<String>,
    pub ratio: bool,
    pub percent: bool,
    pub spelled: bool,
    pub sentence: Option<usize>,
    pub item: Option<Span>,
    pub subject: Option<Span>,
    pub predicate: Option<Span>,
    pub counterparty: Option<Span>,
    pub connector: Option<Span>,
}

fn at(source: Source, t: &Token) -> Span {
    Span {
        source,
        start: t.lo,
        end: t.hi,
    }
}
fn unique(mut it: impl Iterator<Item = Span>) -> Option<Span> {
    let s = it.next()?;
    it.next().is_none().then_some(s)
}

pub(super) fn extract(q: &str, p: &str) -> Result<(Target, Vec<Observation>, Vec<Span>), Refusal> {
    extract_in(q, p, None)
}

// Only internal callers may supply a segmentation of the full premise.
// Ordinary ASTRA users retain Reading's list-aware sentence boundaries.
pub(super) fn extract_in(
    q: &str,
    p: &str,
    prose: Option<&[(usize, usize)]>,
) -> Result<(Target, Vec<Observation>, Vec<Span>), Refusal> {
    extract_in_mode(q, p, prose, false)
}
/// Preserve source occurrences even when all information is in one part.
pub(super) fn extract_research(
    q: &str,
    p: &str,
) -> Result<(Target, Vec<Observation>, Vec<Span>), Refusal> {
    extract_in_mode(q, p, None, true)
}
fn extract_in_mode(
    q: &str,
    p: &str,
    prose: Option<&[(usize, usize)]>,
    single_part: bool,
) -> Result<(Target, Vec<Observation>, Vec<Span>), Refusal> {
    if single_part {
        super::super::source_bounds_research(q, p).map_err(|_| Refusal::Source)?;
    } else {
        super::super::source_bounds(q, p).map_err(|_| Refusal::Source)?;
    }
    let reading = Reading::new(q, p);
    let questions = reading.question_tokens();
    let passage = reading.passage_tokens();
    let mut target = Target {
        question: Some(Span {
            source: Source::Question,
            start: 0,
            end: q.len(),
        }),
        owner: unique(
            questions
                .iter()
                .filter(|x| x.capital && passage.iter().any(|y| y.capital && y.lower == x.lower))
                .map(|x| at(Source::Question, x)),
        ),
        ..Target::default()
    };
    // These annotations are visible even outside the certified fragment.
    // They never dispatch a solver or authorize a source.
    for (source, tokens) in [(Source::Passage, passage), (Source::Question, questions)] {
        for t in tokens {
            let span = at(source, t);
            match t.lower.as_str() {
                "now" | "initially" | "before" | "after" | "then" | "earlier" | "départ"
                | "maintenant" | "avant" | "après" | "initialement" | "puis" => {
                    target.temporal.push(span)
                }
                "each" | "every" | "all" | "some" | "many" | "combien" | "chaque" | "tous"
                | "plusieurs" => target.quantifiers.push(span),
                "about" | "almost" | "approximately" | "maybe" | "if" | "not" | "never"
                | "environ" | "presque" | "si" | "pas" | "jamais" => {
                    target.qualifications.push(span)
                }
                _ => {}
            }
        }
    }
    let mut obs = Vec::new();
    // Scan complete clauses independently using the existing lexical
    // contract. A failed clause poisons the document, never just one hit.
    // The global graph budget applies after binding, not to the total of
    // selected, rejected and metadata numbers in a single scanner buffer.
    let fr = localized(&q.to_lowercase());
    let mut hits = Vec::new();
    let mut unparsed = Vec::new();
    for (sid, (lo, hi)) in prose
        .unwrap_or_else(|| reading.spans())
        .iter()
        .copied()
        .enumerate()
        .map(|(i, bounds)| (Some(i), bounds))
        .chain([(None, (0, q.len()))])
    {
        let (source, raw, tokens) = if sid.is_some() {
            (Source::Passage, &p[lo..hi], passage)
        } else {
            (Source::Question, q, questions)
        };
        hits.clear();
        if scan::scan(raw, sid, fr, &mut hits).is_none() {
            unparsed.push(Span {
                source,
                start: lo,
                end: hi,
            });
            continue;
        }
        if obs.len() + hits.len() > super::super::MAX_NODES {
            return Err(Refusal::Budget);
        }
        for hit in &hits {
            let number = Span {
                source,
                start: lo + hit.range.start,
                end: lo + hit.range.end,
            };
            let before = &tokens[tokens.partition_point(|t| t.lo < lo)
                ..tokens.partition_point(|t| t.hi <= number.start)];
            let after = &tokens[tokens.partition_point(|t| t.lo < number.end)
                ..tokens.partition_point(|t| t.hi <= hi)];
            let peer = after.iter().position(|t| t.capital);
            obs.push(Observation {
                number,
                magnitude: hit.n.render(),
                unit_kind: hit.unit.map(|u| u.kind),
                scale: hit.unit.map(|u| u.factor.render()),
                ratio: hit.ratio,
                percent: hit.percent,
                spelled: hit.spelled,
                sentence: hit.sid,
                subject: before.iter().find(|t| t.capital).map(|t| at(source, t)),
                predicate: before.last().map(|t| at(source, t)),
                item: after.first().map(|t| at(source, t)),
                counterparty: peer.map(|j| at(source, &after[j])),
                connector: peer.filter(|&j| j >= 2).map(|j| at(source, &after[j - 1])),
            });
        }
    }
    target.item = unique(
        questions
            .iter()
            .filter(|t| {
                !t.capital
                    && obs.iter().any(|o| {
                        o.item.is_some_and(|s| {
                            s.source == Source::Passage
                                && p[s.start..s.end].to_lowercase() == t.lower
                        })
                    })
            })
            .map(|t| at(Source::Question, t)),
    );
    for (source, tokens) in [(Source::Passage, passage), (Source::Question, questions)] {
        for t in tokens
            .iter()
            .filter(|t| t.lower.chars().any(char::is_numeric))
        {
            if !obs.iter().any(|o| {
                o.number.source == source && o.number.start <= t.lo && o.number.end >= t.hi
            }) {
                unparsed.push(at(source, t));
            }
        }
    }
    Ok((target, obs, unparsed))
}
