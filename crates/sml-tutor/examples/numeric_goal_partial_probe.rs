//! Offline reviewer-labelled goal referent diagnostic. No production dispatch.
use serde::Deserialize;
use sml_core::tutor::partial_anf_projection::{predict, verify, LocalVerdict};
use std::io::{self, BufRead};
#[derive(Deserialize)]
struct Candidate {
    name: String,
    feature_mask: u16,
    #[serde(default)]
    context_mask: Option<String>,
    label: bool,
}
#[derive(Deserialize)]
struct Row {
    split: String,
    target_names: Vec<String>,
    baseline: Vec<String>,
    candidates: Vec<Candidate>,
}
fn features(raw: u16, degree: u8) -> (usize, u128) {
    let x = u32::from(raw >> 1);
    let mut mask = 0;
    let mut width = 0;
    for subset in 0..(1u32 << 13) {
        if subset.count_ones() <= u32::from(degree) {
            if x & subset == subset {
                mask |= 1u128 << width;
            }
            width += 1;
        }
    }
    (width, mask)
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut rows = vec![];
    for l in io::stdin().lock().lines() {
        rows.push(serde_json::from_str::<Row>(&l?)?);
    }
    let context = std::env::args().nth(1).as_deref() == Some("--context");
    let degrees = if context { vec![0] } else { vec![1, 2] };
    for degree in degrees {
        let cols = if context { 95 } else { features(0, degree).0 };
        let candidate_features = |c: &Candidate| {
            if context {
                c.context_mask
                    .as_ref()
                    .expect("context schema")
                    .parse::<u128>()
                    .expect("context mask")
            } else {
                features(c.feature_mask, degree).1
            }
        };
        let train: Vec<_> = rows
            .iter()
            .filter(|r| r.split == "train")
            .flat_map(|r| {
                r.candidates
                    .iter()
                    .map(|c| (candidate_features(c), c.label))
            })
            .collect();
        assert!(train.len() <= 128);
        let mut entailed = 0;
        let mut opposed = 0;
        let mut inconsistent = 0;
        let mut incomplete = 0;
        let mut correct = 0;
        let mut new_false_positive = 0;
        let mut total = 0;
        let mut fully_determined = 0;
        let mut exact_document = 0;
        let mut baseline_exact = 0;
        let mut docs = 0;
        for r in rows.iter().filter(|r| r.split == "held_annotation_family") {
            docs += 1;
            let target: std::collections::BTreeSet<_> = r.target_names.iter().collect();
            let baseline: std::collections::BTreeSet<_> = r.baseline.iter().collect();
            baseline_exact += usize::from(target == baseline);
            let mut selected = std::collections::BTreeSet::new();
            let mut known = !r.candidates.is_empty();
            for c in &r.candidates {
                total += 1;
                let query = candidate_features(c);
                let v = predict(cols, &train, query, 100000);
                match v {
                    LocalVerdict::Entailed { value, .. } => {
                        assert!(verify(cols, &train, query, v));
                        entailed += 1;
                        correct += usize::from(value == c.label);
                        if value {
                            selected.insert(&c.name);
                            new_false_positive += usize::from(!c.label);
                        }
                    }
                    LocalVerdict::Opposed { .. } => {
                        assert!(verify(cols, &train, query, v));
                        opposed += 1;
                        known = false;
                    }
                    LocalVerdict::Inconsistent { .. } => {
                        assert!(verify(cols, &train, query, v));
                        inconsistent += 1;
                        known = false;
                    }
                    LocalVerdict::Incomplete => {
                        incomplete += 1;
                        known = false;
                    }
                }
            }
            fully_determined += usize::from(known);
            exact_document += usize::from(known && selected == target);
        }
        println!("context={context} degree={degree} cols={cols} train_rows={} held_docs={docs} held_rows={total} entailed={entailed} correct={correct} false_positive={new_false_positive} opposed={opposed} inconsistent={inconsistent} incomplete={incomplete} fully_determined={fully_determined} exact_document={exact_document} baseline_exact={baseline_exact}",train.len());
    }
    Ok(())
}
