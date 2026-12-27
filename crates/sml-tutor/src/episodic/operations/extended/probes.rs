//! Offline teaching aid. A known result can fit several programs by
//! coincidence. Ask which program still works after one small edit. No
//! inferred answer, text or identity is written back into the plan bank.
use super::{example, relations, text, Digest, Formula, PlanBank, CAP, MAX_PLANS, N};
use serde::Serialize;
use std::collections::BTreeMap;

/// All spans are byte offsets in the original UTF-8 field. Each list
/// contains catalogue expressions giving the map key AFTER the edit.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct LessonProbe {
    pub index: usize,
    pub operand: usize,
    pub inputs: Vec<String>,
    pub source: &'static str,
    pub start: usize,
    pub end: usize,
    pub original: u32,
    pub replacement: u32,
    pub alternatives: BTreeMap<u32, Vec<String>>,
}
fn integer(n: N) -> Option<u32> {
    if !n.whole() || n < N::ONE || n > N::int(999_999) {
        return None;
    }
    n.render().parse().ok()
}

// Reject edits that would silently remove any candidate. Prefer the
// largest number of separated pairs. Ties keep the smallest perturbation.
fn partition(formulas: &[&Formula], numbers: &[N]) -> Option<(usize, BTreeMap<u32, Vec<String>>)> {
    let mut groups = BTreeMap::<u32, Vec<String>>::new();
    let mut score = 0;
    for (i, f) in formulas.iter().enumerate() {
        let value = integer(f.eval(numbers)?)?;
        let same = groups.entry(value).or_default();
        score += i - same.len();
        same.push(f.describe());
    }
    (score > 0).then_some((score, groups))
}

impl PlanBank {
    /// Only the exact original fitting set can be examined here. Already
    /// annotated programs are skipped. A proposed edit needs teacher review.
    pub fn lesson_probes(&self, training: &str) -> Result<Vec<LessonProbe>, &'static str> {
        if Digest::of(training.as_bytes()).to_hex() != self.training {
            return Err("expected original training split");
        }
        let mut out = Vec::new();
        for (index, line) in training.lines().enumerate() {
            if index >= CAP {
                return Err("training cap");
            }
            if self.ranker.is_some() && line.matches('\t').count() == 3 {
                continue;
            }
            let (q, p, y) = super::super::super::row(line)?;
            if let Some(probe) = self.probe(index, q, p, y) {
                out.push(probe)
            }
        }
        Ok(out)
    }

    fn probe(&self, index: usize, q: &str, p: &str, y: u32) -> Option<LessonProbe> {
        let x = example(q, p)?;
        if x.features.is_empty() || x.numbers.len() > 4 || !(1..=999_999).contains(&y) {
            return None;
        }
        let guard = self
            .ranker
            .as_ref()
            .map(|_| relations::Constraints::new(q, p, &x.hits));
        let formulas = self
            .catalog(x.numbers.len())
            .iter()
            .filter(|f| guard.as_ref().is_none_or(|g| g.permits(f)))
            .filter(|f| f.eval(&x.numbers) == Some(N::int(y.into())))
            .take(MAX_PLANS + 1)
            .collect::<Vec<_>>();
        if !(2..=MAX_PLANS).contains(&formulas.len()) {
            return None;
        }
        let spans = text::sentences(p);
        let mut best = None;
        let mut most = 0;
        for delta in [1, -1, 2, -2] {
            for (i, h) in x.hits.iter().enumerate() {
                if h.spelled || h.ratio || h.percent || h.multiplier {
                    continue;
                }
                let Some(original) = integer(h.n) else {
                    continue;
                };
                let Some(replacement) = original
                    .checked_add_signed(delta)
                    .filter(|n| (2..=999_999).contains(n))
                else {
                    continue;
                };
                // Keep singulars and grammatical number unchanged.
                if original == 1 {
                    continue;
                }
                let (source, field, offset) = match h.sid {
                    None => ("question", q, 0),
                    Some(s) => ("passage", p, spans[s].0),
                };
                let (start, end) = (offset + h.range.start, offset + h.range.end);
                if field.get(start..end)? != original.to_string() {
                    continue;
                }
                let mut numbers = x.numbers.clone();
                numbers[i] = N::int(replacement.into());
                let Some((score, alternatives)) = partition(&formulas, &numbers) else {
                    continue;
                };
                if score <= most {
                    continue;
                }
                let mut variant = field.to_owned();
                variant.replace_range(start..end, &replacement.to_string());
                let (new_q, new_p) = if h.sid.is_some() {
                    (q, variant.as_str())
                } else {
                    (variant.as_str(), p)
                };
                let Some(edited) = example(new_q, new_p) else {
                    continue;
                };
                if edited.numbers != numbers
                    || edited.evidence != x.evidence
                    || edited.hits.iter().zip(&x.hits).any(|(a, b)| {
                        a.sid != b.sid
                            || a.unit != b.unit
                            || a.noun != b.noun
                            || a.percent != b.percent
                            || a.ratio != b.ratio
                            || a.multiplier != b.multiplier
                    })
                {
                    continue;
                }
                if self.ranker.is_some() {
                    let g = relations::Constraints::new(new_q, new_p, &edited.hits);
                    if !formulas.iter().all(|f| g.permits(f)) {
                        continue;
                    }
                }
                best = Some(LessonProbe {
                    index,
                    operand: i + 1,
                    inputs: x.numbers.iter().map(|n| n.render()).collect(),
                    source,
                    start,
                    end,
                    original,
                    replacement,
                    alternatives,
                });
                most = score;
            }
        }
        best
    }
}
