//! TRAIN-only projection of kernel occurrence labels and tactic success labels.
//! Text features prioritize search only. They never add a premise or certify it.
use super::gates::Gates;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const TAILS: [&str; 6] = [
    "assumption",
    "omega",
    "ring",
    "linarith",
    "nlinarith",
    "simp_all",
];
pub const ARMS: [&str; 7] = [
    "base", "static", "fixed", "linear", "blind", "learned", "omega",
];
pub(super) const FEATURES: usize = 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Example {
    statement: String,
    key: String,
    solved: [bool; 6],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Premise {
    key: String,
    goal: String,
    premise: String,
    used: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Train {
    grammar: [String; 6],
    premises: Vec<Premise>,
    rows: Vec<Example>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    // All ranking decisions are frozen before processing an evaluation panel.
    pub(super) relevance: Vec<u64>,
    pub(super) table: Vec<[u8; 4]>,
}

#[derive(Serialize)]
pub struct Diagnostics {
    goals: usize,
    occurrences: usize,
    unused: usize,
    premise_gates: Vec<u64>,
    action_gates: Vec<Vec<u64>>,
    trie_bytes: usize,
    routing_bytes: usize,
    compiled_then_reference_ns: [u128; 2],
}

fn signature(bits: [bool; 8]) -> usize {
    bits.into_iter()
        .enumerate()
        .fold(0, |v, (i, flag)| v | (usize::from(flag) << i))
}

fn order(s: &str) -> bool {
    s.contains(['≤', '≥', '<', '>'])
}

fn words(text: &str) -> BTreeSet<&str> {
    text.split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|s| s.starts_with(char::is_alphabetic))
        .collect()
}

fn relation(h: &str, g: &str) -> usize {
    let a = words(h);
    let b = words(g);
    signature([
        !a.is_disjoint(&b),
        a.intersection(&b).count() >= 2,
        h.contains('='),
        order(h),
        h.contains(['*', '^']),
        order(g),
        g.contains('='),
        h.contains('0'),
    ])
}

// Parse just top-level binders, leaving nested annotations inside their type.
// Unsupported binder syntax gives no retrieval signal.
fn parts(s: &str) -> (Vec<&str>, &str) {
    let mut depth = 0usize;
    let mut start = 0;
    let mut hyps = vec![];
    for (i, c) in s.char_indices() {
        match c {
            '(' | '{' | '[' => {
                if depth == 0 {
                    start = i + 1;
                }
                depth += 1;
            }
            ')' | '}' | ']' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    if let Some((_, ty)) = s[start..i].split_once(':') {
                        if order(ty) || ty.contains(['=', '≠', '∣', '↔']) {
                            hyps.push(ty.trim());
                        }
                    }
                }
            }
            ':' if depth == 0 => return (hyps, s[i + 1..].trim()),
            _ => {}
        }
    }
    (Vec::new(), s)
}

fn shape(s: &str, g: &str) -> usize {
    signature([
        s.contains('ℕ') || s.contains("Nat"),
        s.contains('ℤ') || s.contains("Int"),
        s.contains('ℝ') || s.contains('ℚ'),
        g.contains('='),
        order(g),
        g.contains(['*', '^']),
        g.contains(['/', '%', '∣']),
        g.contains(['∧', '∨', '↔', '→', '∃', '∀']),
    ])
}

// Stronger ablation than masking the two retrieved-premise bits:
// even domain mentions are taken from the conclusion alone.
pub(super) fn conclusion(s: &str) -> usize {
    let (_, g) = parts(s);
    shape(g, g)
}

pub(super) fn conclusion_rows(raw: &[u8]) -> Result<Vec<(u64, bool)>, String> {
    let data: Train = serde_json::from_slice(raw).map_err(|e| e.to_string())?;
    let mut rows = Vec::new();
    for row in data.rows {
        let s = conclusion(&row.statement);
        rows.extend(
            row.solved
                .into_iter()
                .enumerate()
                .map(|(i, y)| (address(s, i), y)),
        );
    }
    Ok(rows)
}

pub(super) fn context(s: &str, relevance: &[u64]) -> usize {
    let (hyps, g) = parts(s);
    let first = hyps
        .iter()
        .copied()
        .max_by_key(|h| relevance[relation(h, g)])
        .unwrap_or("");
    let shape = shape(s, g);
    shape | (usize::from(first.contains('=')) << 8) | (usize::from(order(first)) << 9)
}

pub(super) fn address(shape: usize, action: usize) -> u64 {
    ((shape as u64) << TAILS.len()) | (1 << action)
}

fn best(model: &Gates, shape: usize) -> u8 {
    // Ties prefer the first action in the immutable grammar.
    let mut choice = 0;
    let mut highest = f64::NEG_INFINITY;
    for action in 0..TAILS.len() {
        let p = model.score(address(shape, action));
        if p > highest {
            highest = p;
            choice = action as u8;
        }
    }
    choice
}

fn equivalent(model: &Gates) -> Result<(), String> {
    for x in 0..65536 {
        if model.score(x).to_bits() != model.reference_score(x).to_bits() {
            return Err("compiled readout mismatch".into());
        }
    }
    Ok(())
}

pub(super) struct Training {
    pub(super) ranker: Gates,
    pub(super) relevance: Vec<u64>,
    pub(super) joint: Vec<(u64, bool)>,
    pub(super) blind: Vec<(u64, bool)>,
    pub(super) occurrences: usize,
    pub(super) unused: usize,
}

pub(super) fn prepare(raw: &[u8]) -> Result<Training, String> {
    let data: Train = serde_json::from_slice(raw).map_err(|e| e.to_string())?;
    if data.grammar != TAILS || data.rows.is_empty() || data.rows.len() > 160 {
        return Err("unexpected grammar or TRAIN size".into());
    }
    let mut seen = BTreeSet::new();
    let mut labels = vec![];
    for h in &data.premises {
        if h.key.len() != 64 || h.goal.is_empty() || h.premise.is_empty() {
            return Err("invalid binder".into());
        }
        labels.push((relation(&h.premise, &h.goal) as u64, h.used));
    }
    let ranker = Gates::fit(&labels)?;
    equivalent(&ranker)?;
    let relevance: Vec<_> = (0..256).map(|x| ranker.score(x).to_bits()).collect();
    let mut joint = Vec::new();
    let mut blind = Vec::new();
    for row in &data.rows {
        if !seen.insert(&row.key) || row.key.len() != 64 || !row.solved.contains(&true) {
            return Err("duplicate or unproved header".into());
        }
        let shape = context(&row.statement, &relevance);
        for (i, &success) in row.solved.iter().enumerate() {
            joint.push((address(shape, i), success));
            blind.push((address(shape & 255, i), success));
        }
    }
    Ok(Training {
        ranker,
        relevance,
        joint,
        blind,
        occurrences: labels.len(),
        unused: labels.iter().filter(|x| !x.1).count(),
    })
}

pub(super) fn legacy(data: &Training) -> Result<[Gates; 4], String> {
    let Training { joint, blind, .. } = data;
    let models = [
        Gates::fit_fixed(joint)?,
        Gates::fit_linear(joint)?,
        Gates::fit(blind)?,
        Gates::fit(joint)?,
    ];
    for model in &models {
        equivalent(model)?;
    }
    Ok(models)
}

pub fn fit(raw: &[u8]) -> Result<(Policy, Diagnostics), String> {
    let data = prepare(raw)?;
    let models = legacy(&data)?;
    let Training {
        ranker,
        relevance,
        joint,
        occurrences,
        unused,
        ..
    } = data;
    let table = (0..FEATURES)
        .map(|s| {
            [
                best(&models[0], s),
                best(&models[1], s),
                best(&models[2], s & 255),
                best(&models[3], s),
            ]
        })
        .collect();
    let stats = Diagnostics {
        compiled_then_reference_ns: super::timing::compare(&models[3])?,
        goals: joint.len() / TAILS.len(),
        occurrences,
        unused,
        premise_gates: ranker.selected().to_vec(),
        action_gates: models.iter().map(|m| m.selected().to_vec()).collect(),
        trie_bytes: ranker.node_bytes() + models[3].node_bytes(),
        routing_bytes: ranker.routing_bytes() + models[3].routing_bytes(),
    };
    Ok((Policy { relevance, table }, stats))
}

impl Policy {
    /// One priority per arm, no feedback from Lean at inference time.
    pub fn choices(&self, statement: &str) -> Result<[u8; 7], String> {
        if self.relevance.len() != 256 || self.table.len() != FEATURES {
            return Err("incomplete frozen policy".into());
        }
        let [fixed, linear, blind, learned] = self.table[context(statement, &self.relevance)];
        let ids = [0, 4, fixed, linear, blind, learned, 1];
        if ids.iter().any(|&i| i as usize >= TAILS.len()) {
            return Err("action out of range".into());
        }
        Ok(ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranking_uses_only_available_hypotheses() {
        let s = "(x y : ℕ) (h : x = (1 : ℕ)) (k : x < y) : y > 0";
        let (hyps, g) = parts(s);
        assert_eq!(hyps, ["x = (1 : ℕ)", "x < y"]);
        assert_eq!(g, "y > 0");
        let mut rank = [0; 256];
        rank[relation(hyps[0], g)] = 1;
        let a = context(s, &rank);
        rank[relation(hyps[1], g)] = 2;
        let b = context(s, &rank);
        assert_eq!(a >> 8, 1);
        assert_eq!(b >> 8, 2);
        assert_eq!(a & 255, b & 255);
        assert_eq!(context("(x : ℕ) : x = x", &rank) >> 8, 0);
    }

    #[test]
    fn no_repair_of_incomplete_policy_or_unseen_evaluation_schema() {
        let model = Policy {
            relevance: vec![0; 256],
            table: vec![[0, 1, 2, 6]; FEATURES],
        };
        assert!(model.choices(": True").is_err());
        assert!(fit(br#"{"statement":"theorem foo : True"}"#).is_err());
    }
}
