//! Finite contract inclusion, then paired review on independently annotated
//! passages. Evaluation cannot add a label, update the active model or promote.
use super::*;
use serde::Deserialize;

#[derive(Serialize, Default)]
pub struct Headings {
    pub kept: Vec<&'static str>,
    pub gained: Vec<&'static str>,
    pub lost: Vec<&'static str>,
    pub uncovered: Vec<&'static str>,
    pub conflicting: Vec<&'static str>,
}

fn headings(before: &Model, after: &Model) -> Headings {
    let mut result = Headings::default();
    for &(label, approved) in witness::CONTRACT {
        let old = before.classify(label, &mut Vec::new());
        let new = after.classify(label, &mut Vec::new());
        match (old == Ok(approved), new == Ok(approved)) {
            (true, true) => result.kept.push(label),
            (true, false) => result.lost.push(label),
            (false, true) => result.gained.push(label),
            (false, false) => result.uncovered.push(label),
        }
        if new.is_ok_and(|field| field != approved) {
            result.conflicting.push(label);
        }
    }
    result
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Example {
    question: String,
    passage: String,
    target: Target,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
enum Target {
    Answer {
        value: String,
        unit: String,
        included: Vec<usize>,
    },
    Refusal(Refusal),
}

fn same_proof(mut old: Decision, mut new: Decision) -> std::result::Result<bool, &'static str> {
    // Exactly the same input, intent, row selections, sources, program, gate
    // receipts, verdict and result. Timings are never part of a replay.
    for d in [&mut old, &mut new] {
        d.lesson_sha256.clear();
        d.role_votes.clear();
    }
    let encode = |d: &Decision| serde_json::to_vec(d).map_err(|_| "scope decision encoding");
    Ok(encode(&old)? == encode(&new)?)
}

fn operational(r: Refusal) -> bool {
    matches!(
        r,
        Refusal::Source | Refusal::Program | Refusal::Budget | Refusal::Native | Refusal::Parity
    )
}

#[derive(Serialize)]
pub struct Review {
    format: &'static str,
    baseline_sha256: String,
    candidate_sha256: String,
    panel_sha256: String,
    gate_budget: usize,
    pub headings: Headings,
    pub retained: usize,
    pub gained: Vec<usize>,
    pub lost: Vec<usize>,
    pub proof_changes: Vec<usize>,
    pub unresolved: usize,
    pub refusals_verified: usize,
    pub violations: Vec<usize>,
    pub passes: bool,
}

impl Model {
    /// Strictly positive improvement at both levels, with evidence of a prior
    /// acquisition and a justified refusal. No model is updated by this call.
    pub fn review(
        &self,
        candidate: &Self,
        panel: &str,
        gate_budget: usize,
    ) -> std::result::Result<Review, &'static str> {
        let mut r = Review {
            format: "sml-quantity-retention-v1",
            baseline_sha256: self.digest.clone(),
            candidate_sha256: candidate.digest.clone(),
            panel_sha256: Digest::of(panel.as_bytes()).to_hex(),
            gate_budget,
            headings: headings(self, candidate),
            retained: 0,
            gained: Vec::new(),
            lost: Vec::new(),
            proof_changes: Vec::new(),
            unresolved: 0,
            refusals_verified: 0,
            violations: Vec::new(),
            passes: false,
        };
        let mut seen = BTreeSet::new();
        for (index, line) in panel.lines().enumerate() {
            let Example {
                question,
                passage,
                target,
            } = serde_json::from_str(line).map_err(|_| "scope review example")?;
            source_bounds(&question, &passage).map_err(|_| "scope review source")?;
            let old = self.read(&question, &passage, gate_budget);
            if !seen.insert((old.question_sha256.clone(), old.document_sha256.clone())) {
                return Err("duplicate scope review input");
            }
            let new = candidate.read(&question, &passage, gate_budget);
            let fault = [old.refusal, new.refusal]
                .into_iter()
                .flatten()
                .any(operational);
            let violation = match target {
                Target::Refusal(reason) => {
                    if operational(reason) {
                        return Err("runtime failure is not a semantic refusal");
                    }
                    let valid = new.refusal == Some(reason) && new.answer.is_none();
                    r.refusals_verified += usize::from(valid);
                    !valid
                }
                Target::Answer {
                    value,
                    unit,
                    included,
                } => {
                    if value.is_empty()
                        || !value.bytes().all(|v| v.is_ascii_digit())
                        || (value.len() > 1 && value.starts_with('0'))
                        || unit.trim().is_empty()
                        || included.is_empty()
                        || included.windows(2).any(|p| p[0] >= p[1])
                        || included
                            .last()
                            .is_some_and(|&row| row >= passage.lines().count().saturating_sub(1))
                    {
                        return Err("scope review target");
                    }
                    let exact = |d: &Decision| {
                        d.checks.binding
                            && d.checks.program
                            && d.checks.conclusion
                            && d.checks.native != d.steps.is_empty()
                            && d.answer.as_deref() == Some(value.as_str())
                            && d.unit.as_deref() == Some(unit.as_str())
                            && d.records
                                .iter()
                                .enumerate()
                                .filter_map(|(j, row)| {
                                    (row.selection == Selection::Included).then_some(j)
                                })
                                .eq(included.iter().copied())
                    };
                    let (a, b) = (exact(&old), exact(&new));
                    let wrong = new.answer.is_some() && !b;
                    match (a, b) {
                        (true, true) if same_proof(old, new)? => r.retained += 1,
                        (true, true) => r.proof_changes.push(index),
                        (true, false) => r.lost.push(index),
                        (false, true) => r.gained.push(index),
                        (false, false) => r.unresolved += 1,
                    }
                    wrong
                }
            };
            if violation || fault {
                r.violations.push(index);
            }
        }
        if seen.is_empty() {
            return Err("empty scope review");
        }
        r.passes = r.headings.lost.is_empty()
            && r.headings.conflicting.is_empty()
            && !r.headings.gained.is_empty()
            && r.retained > 0
            && !r.gained.is_empty()
            && r.refusals_verified > 0
            && r.lost.is_empty()
            && r.proof_changes.is_empty()
            && r.violations.is_empty();
        Ok(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_supported_heading_is_distinct_and_has_an_observable_drop() {
        let labels = include_str!("../../../../../../../../scripts/episodic/scoped/columns.tsv");
        let full = Model::fit(labels).unwrap();
        let mut distinct = BTreeSet::new();
        for &(heading, field) in witness::CONTRACT {
            assert!(distinct.insert(heading));
            assert_eq!(heading, heading.trim().to_lowercase());
            assert_eq!(full.classify(heading, &mut Vec::new()), Ok(field));
            // Withhold all example captions that vote on the selected heading.
            let remaining = labels
                .lines()
                .filter(|s| {
                    let (_, label) = s.split_once('\t').unwrap();
                    !label
                        .split_whitespace()
                        .any(|token| heading.split_whitespace().any(|w| w == token))
                })
                .collect::<Vec<_>>()
                .join("\n");
            let partial = Model::fit(&remaining).unwrap();
            let down = headings(&full, &partial);
            assert!(down.lost.contains(&heading));
            assert_eq!(down.lost, headings(&partial, &full).gained);
        }
        assert_eq!(distinct.len(), 35);
    }
}
