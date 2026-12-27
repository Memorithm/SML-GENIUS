//! Shadow-only experiment: measure sentence influence on a frozen reader.
//! No visibility from the response API. The second reading is not a proof.
//! All inputs are content pinned. Do not publish private output journals.
use serde::{Deserialize, Serialize};
use sml_core::tutor::hash::Digest;
use sml_tutor::episodic::{
    operations::{
        extended::plans::{PlanBank, IMAGE_CAP},
        Selector,
    },
    text::{self, Token},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Read, Write},
    time::Instant,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Off,
    Shape,
    Words,
    Joint,
    Linked,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Label {
    sentence: String,
    metadata: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    question: String,
    passage: String,
}

fn numeric(t: &Token) -> bool {
    t.lower.chars().any(char::is_numeric)
}
fn features(ts: &[Token], m: Mode) -> BTreeSet<String> {
    let mut keys = BTreeSet::from(["bias".to_owned()]);
    let position = ts.iter().position(numeric).unwrap_or(ts.len());
    if m != Mode::Words {
        keys.insert(format!("length={}", ts.len().min(12)));
        keys.insert(format!("left={}", position.min(6)));
        keys.insert(format!(
            "right={}",
            ts.len().saturating_sub(position + 1).min(6)
        ));
        keys.insert(format!(
            "caps={}",
            ts.iter().skip(1).filter(|x| x.capital).count().min(3)
        ));
    }
    if m != Mode::Shape {
        for (i, t) in ts.iter().enumerate().filter(|(_, t)| !numeric(t)) {
            keys.insert(format!("word={}", t.lemma));
            if i.abs_diff(position) == 1 {
                keys.insert(format!(
                    "neighbor={}{}",
                    if i < position { "<" } else { ">" },
                    t.lemma
                ));
            }
        }
    }
    keys
}
#[derive(Default)]
struct Weight {
    w: i64,
    since: i64,
    sum: i64,
}
impl Weight {
    fn accrue(&mut self, step: i64) {
        self.sum += self.w * (step - self.since);
        self.since = step;
    }
}
// Integer averaged perceptron. Lazy accumulation visits only active features.
// Training order, epochs, private labels and revision determine the image.
struct Reader {
    mode: Mode,
    weights: BTreeMap<String, i64>,
    fingerprint: String,
}
impl Reader {
    fn fit(rows: &str, mode: Mode) -> Result<Self> {
        let mut data = Vec::new();
        let mut classes = BTreeSet::new();
        for row in rows.lines() {
            let l: Label = serde_json::from_str(row)?;
            if data.len() >= 16_384 || l.sentence.len() > 2048 {
                return Err("lesson budget".into());
            }
            let tokens = text::tokenize(&l.sentence);
            if tokens.iter().filter(|t| numeric(t)).count() != 1 {
                return Err("single numerical token required".into());
            }
            classes.insert(l.metadata);
            data.push((features(&tokens, mode), if l.metadata { 1 } else { -1 }));
        }
        if classes.len() != 2 {
            return Err("both classes required".into());
        }
        let mut active = BTreeMap::<String, Weight>::new();
        let mut step = 0;
        for _ in 0..8 {
            for (keys, y) in &data {
                let score: i64 = keys.iter().filter_map(|k| active.get(k)).map(|a| a.w).sum();
                if score * y <= 0 {
                    for key in keys {
                        let a = active.entry(key.clone()).or_default();
                        a.accrue(step);
                        a.w += y;
                    }
                }
                step += 1;
            }
        }
        let weights: BTreeMap<String, i64> = active
            .into_iter()
            .map(|(key, mut a)| {
                a.accrue(step);
                (key, a.sum)
            })
            .collect();
        let fingerprint = Digest::of(&serde_json::to_vec(&weights)?).to_hex();
        Ok(Self {
            mode,
            weights,
            fingerprint,
        })
    }
    fn score(&self, q: &[Token], clause: &str) -> Option<(i64, bool)> {
        let ts = text::tokenize(clause);
        if ts.iter().filter(|x| numeric(x)).count() != 1 {
            return None;
        }
        let score = features(&ts, self.mode)
            .iter()
            .filter_map(|k| self.weights.get(k))
            .sum();
        let shared = ts.iter().any(|t| {
            q.iter()
                .any(|u| t.lemma == u.lemma && (numeric(t) || t.lemma.chars().count() >= 4))
        });
        Some((score, shared))
    }
    fn project(&self, q: &str, p: &str) -> Projection {
        let qs = text::tokenize(q);
        let bounds = text::sentences(p);
        let mut a = Projection::default();
        if bounds.len() < 2 {
            return a;
        }
        let ends = [bounds[0], bounds[bounds.len() - 1]];
        let mut proposals = vec![];
        for (i, (start, end)) in ends.into_iter().enumerate() {
            let score = self.score(&qs, &p[start..end]);
            a.edges[i] = score;
            if score.is_some_and(|(v, shared)| v > 0 && !(shared && self.mode == Mode::Linked)) {
                proposals.push((i, start, end));
            }
        }
        if self.mode == Mode::Off {
            return a;
        }
        if let [(i, start, end)] = proposals.as_slice() {
            let (lo, hi) = if *i == 0 {
                (*end, p.len())
            } else {
                (0, *start)
            };
            let part = &p[lo..hi];
            let rest = part.trim();
            let offset = lo + (part.len() - part.trim_start().len());
            // Only delete a complete outer sentence. Preserve original
            // offsets, never produce a fused sentence at a cut.
            if p[..bounds[0].0].trim().is_empty()
                && p[bounds[bounds.len() - 1].1..].trim().is_empty()
                && !rest.is_empty()
                && rest.chars().any(char::is_numeric)
            {
                a.proposed_removal = Some([*start, *end]);
                a.kept = Some([offset, offset + rest.len()]);
            }
        }
        a
    }
}
#[derive(Default, Serialize)]
struct Projection {
    edges: [Option<(i64, bool)>; 2],
    proposed_removal: Option<[usize; 2]>,
    kept: Option<[usize; 2]>,
}
#[derive(Serialize, PartialEq, Eq)]
struct Observation {
    value: Option<String>,
    program: Option<String>,
    operator: Option<&'static str>,
    source_bytes: Vec<[usize; 2]>,
}
fn observe(
    bank: &PlanBank,
    selector: &Selector,
    q: &str,
    p: &str,
    offset: usize,
) -> Result<Observation> {
    let (answer, program) = bank.predict(selector, q, p);
    let spans = text::sentences(p);
    let mut source_bytes = vec![];
    if let Some(a) = &answer {
        for &idx in &a.evidence {
            let &(lo, hi) = spans.get(idx).ok_or("invalid V5 citation")?;
            source_bytes.push([lo + offset, hi + offset]);
        }
    }
    Ok(Observation {
        operator: answer.as_ref().map(|a| a.operator),
        value: answer.map(|a| a.text),
        program,
        source_bytes,
    })
}
fn pinned(path: &str, pin: &str, max: usize) -> Result<Vec<u8>> {
    if !std::fs::symlink_metadata(path)?.is_file() {
        return Err("regular file required".into());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(max as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > max || bytes.is_empty() || Digest::of(&bytes).to_hex() != pin {
        return Err("input pin or budget".into());
    }
    Ok(bytes)
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [ops, op, bank, bp, train, tp, docs, dp, mode] = args.as_slice() else {
        return Err("OPS PIN BANK PIN LABELS PIN DOCS PIN off|shape|words|joint|linked".into());
    };
    let a = pinned(ops, op, 1 << 20)?;
    let b = pinned(bank, bp, IMAGE_CAP)?;
    let sel = Selector::decode(&a, Digest::of(&a)).ok_or("reader")?;
    let bank = PlanBank::decode(&b, Digest::of(&b)).ok_or("bank")?;
    let m: Mode = serde_json::from_value(serde_json::Value::String(mode.clone()))?;
    let reader = Reader::fit(std::str::from_utf8(&pinned(train, tp, 4 << 20)?)?, m)?;
    let docs = pinned(docs, dp, 128 << 20)?;
    let mut out = std::io::stdout().lock();
    for (i, line) in std::str::from_utf8(&docs)?.lines().enumerate() {
        let Input {
            passage: p,
            question: q,
        } = serde_json::from_str(line)?;
        if p.trim().is_empty()
            || q.trim().is_empty()
            || p.len() > 16384
            || q.len() > 2048
            || p.chars().chain(q.chars()).any(char::is_control)
        {
            return Err("unsupported source".into());
        }
        let start = Instant::now();
        let scope = reader.project(&q, &p);
        let [lo, hi] = scope.kept.unwrap_or([0, p.len()]);
        let prepare_ns = start.elapsed().as_nanos();
        let baseline = observe(&bank, &sel, &q, &p, 0)?;
        let shadow = observe(&bank, &sel, &q, &p[lo..hi], lo)?;
        let total_ns = start.elapsed().as_nanos();
        if scope.kept.is_none() && baseline != shadow {
            return Err("identity drift".into());
        }
        let row = serde_json::json!({"schema":"sml.astra.influence.v1","mode":m,"selector":op,
            "bank":bp,"train":tp,"weights":reader.fingerprint,"input":dp,"row":i,"scope":scope,
            "baseline":baseline,"shadow":shadow,"semantic_proof":false,"admitted":false});
        serde_json::to_writer(&mut out, &row)?;
        writeln!(out)?;
        eprintln!("{prepare_ns}\t{total_ns}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const LABELS: &str = r#"{"sentence":"Reference label 38.","metadata":true}
{"sentence":"Nina has 8 rings.","metadata":false}"#;
    #[test]
    fn neutral_values_and_independent_veto() {
        let model = Reader::fit(LABELS, Mode::Linked).unwrap();
        let p = "Reference label 7291. Nina has 7 rings.";
        let q = "How many rings?";
        let [lo, hi] = model.project(q, p).kept.unwrap();
        assert_eq!(&p[lo..hi], "Nina has 7 rings.");
        assert_eq!(model.project("Which reference?", p).kept, None);
        assert!(model
            .project(q, "Reference label 2. Reference label 20.")
            .kept
            .is_none());
        assert_eq!(
            model.score(&[], "Reference label 72."),
            model.score(&[], "Reference label 451.")
        );
        assert_eq!(
            Reader::fit(LABELS, Mode::Off).unwrap().project(q, p).kept,
            None
        );
    }
    #[test]
    fn reject_answers_in_training_or_prediction() {
        assert!(Reader::fit(&LABELS.replace("metadata", "answer"), Mode::Words).is_err());
        assert!(serde_json::from_str::<Input>(
            r#"{"passage":"A","question":"B","metadata":false}"#
        )
        .is_err());
    }
}
