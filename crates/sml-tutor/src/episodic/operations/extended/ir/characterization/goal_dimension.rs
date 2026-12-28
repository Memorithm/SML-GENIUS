//! Source-only learned target-dimension hypotheses. TRAIN label is an explicit
//! interrogative unit. Mask all question unit tokens; no answer value used.
use super::super::super::units::Unit;
use super::super::Source;
use super::{
    grounded_problem::{inventory, ScalarInventory},
    output_unit,
};
use crate::episodic::text::tokenize;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};
const MAX_DOCUMENTS: usize = 8192;
#[derive(Debug, Serialize)]
pub struct TrainingReceipt {
    pub offered: usize,
    pub explicit_targets: usize,
    pub features: usize,
    pub classes: usize,
    pub updates: usize,
}
#[derive(Debug, Serialize)]
pub struct Vote {
    pub kind: String,
    pub score: i64,
}
#[derive(Debug, Serialize)]
pub struct Prediction {
    pub ranked: Vec<Vote>,
    pub source_unit_prior: String,
    pub majority_prior: String,
    pub semantic_verified: bool,
}
pub struct GoalDimensionModel {
    names: Vec<String>,
    counts: Vec<usize>,
    weights: Vec<Vec<i64>>,
    dictionary: HashMap<String, usize>,
    pub receipt: TrainingReceipt,
}
pub struct SourceDocument {
    pub question: String,
    pub passage: String,
}
fn features(q: &str, s: &ScalarInventory) -> (Vec<String>, BTreeMap<String, usize>) {
    let ts: Vec<_> = tokenize(q)
        .into_iter()
        .map(|t| {
            if Unit::from(&t.lower).is_some() {
                "UNIT".to_owned()
            } else if t.lower.chars().any(char::is_numeric) {
                "NUM".to_owned()
            } else {
                t.lower
            }
        })
        .collect();
    let mut f = BTreeSet::new();
    for t in &ts {
        if t != "NUM" {
            f.insert(format!("q:{t}"));
        }
    }
    for w in ts.windows(2) {
        f.insert(format!("q2:{}:{}", w[0], w[1]));
    }
    let mut units: BTreeMap<String, usize> = BTreeMap::new();
    for c in &s.candidates {
        if c.observation.number.source != Source::Passage {
            continue;
        }
        if let Some(k) = c.observation.unit_kind {
            *units.entry(k.to_owned()).or_default() += 1
        }
    }
    for (k, n) in &units {
        f.insert(format!("unit:{k}"));
        f.insert(format!("unit_count:{k}:{}", (*n).min(5)));
        for t in &ts {
            if t != "UNIT" && t != "NUM" && t.len() > 2 {
                f.insert(format!("unit_q:{k}:{t}"));
            }
        }
    }
    f.insert(format!("unit_kinds:{}", units.len().min(5)));
    (f.into_iter().collect(), units)
}
pub fn train(documents: &[SourceDocument]) -> GoalDimensionModel {
    let mut dictionary = HashMap::<String, usize>::new();
    let mut labels = BTreeMap::<String, usize>::new();
    let mut rows = vec![];
    for d in documents.iter().take(MAX_DOCUMENTS) {
        let Some(target) = output_unit::target(&d.question) else {
            continue;
        };
        let Ok(source) = inventory(&d.question, &d.passage) else {
            continue;
        };
        let (f, _) = features(&d.question, &source);
        let i = labels.len();
        let class = *labels.entry(target.kind.to_owned()).or_insert(i);
        let mut fs = vec![];
        for k in f {
            let i = dictionary.len();
            fs.push(*dictionary.entry(k).or_insert(i));
        }
        rows.push((class, fs));
    }
    let mut names = vec![String::new(); labels.len()];
    for (n, &i) in &labels {
        names[i] = n.clone()
    }
    let mut counts = vec![0usize; names.len()];
    for (y, _) in &rows {
        counts[*y] += 1
    }
    let mut w = vec![vec![0i32; dictionary.len()]; names.len()];
    let mut avg = vec![vec![0i64; dictionary.len()]; names.len()];
    let mut stamp = vec![vec![0i64; dictionary.len()]; names.len()];
    let mut tick = 0i64;
    let mut updates = 0;
    for _ in 0..8 {
        for (y, fs) in &rows {
            tick += 1;
            let p = (0..names.len())
                .max_by_key(|&i| {
                    (
                        fs.iter().map(|&f| i64::from(w[i][f])).sum::<i64>(),
                        std::cmp::Reverse(i),
                    )
                })
                .expect("nonempty classes");
            if p == *y {
                continue;
            }
            for (i, sgn) in [(p, -1), (*y, 1)] {
                for &f in fs {
                    avg[i][f] += i64::from(w[i][f]) * (tick - stamp[i][f]);
                    stamp[i][f] = tick;
                    w[i][f] += sgn;
                }
            }
            updates += 1;
        }
    }
    for i in 0..names.len() {
        for f in 0..dictionary.len() {
            avg[i][f] += i64::from(w[i][f]) * (tick + 1 - stamp[i][f]);
        }
    }
    let receipt = TrainingReceipt {
        offered: documents.len(),
        explicit_targets: rows.len(),
        features: dictionary.len(),
        classes: names.len(),
        updates,
    };
    GoalDimensionModel {
        names,
        counts,
        weights: avg,
        dictionary,
        receipt,
    }
}
impl GoalDimensionModel {
    pub fn predict(&self, q: &str, source: &ScalarInventory) -> Option<Prediction> {
        if self.names.is_empty() {
            return None;
        }
        let (f, units) = features(q, source);
        let fs: Vec<_> = f
            .iter()
            .filter_map(|x| self.dictionary.get(x).copied())
            .collect();
        let majority =
            (0..self.names.len()).max_by_key(|&i| (self.counts[i], std::cmp::Reverse(i)))?;
        let prior = (0..self.names.len()).max_by_key(|&i| {
            (
                units.get(&self.names[i]).copied().unwrap_or(0),
                self.counts[i],
                std::cmp::Reverse(i),
            )
        })?;
        let mut ranked: Vec<_> = self
            .names
            .iter()
            .enumerate()
            .map(|(i, k)| Vote {
                kind: k.clone(),
                score: fs.iter().map(|&f| self.weights[i][f]).sum(),
            })
            .collect();
        ranked.sort_by(|a, b| {
            b.score.cmp(&a.score).then_with(|| {
                self.names
                    .iter()
                    .position(|k| k == &a.kind)
                    .cmp(&self.names.iter().position(|k| k == &b.kind))
            })
        });
        Some(Prediction {
            ranked,
            source_unit_prior: self.names[prior].clone(),
            majority_prior: self.names[majority].clone(),
            semantic_verified: false,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn target_unit_words_do_not_leak_into_features() {
        let p = "The rope was 3 meters long.";
        let a = "How many meters?";
        let b = "How many hours?";
        let sa = inventory(a, p).unwrap();
        let sb = inventory(b, p).unwrap();
        assert_eq!(features(a, &sa), features(b, &sb));
        assert_ne!(
            output_unit::target(a).unwrap().kind,
            output_unit::target(b).unwrap().kind
        );
    }
}
