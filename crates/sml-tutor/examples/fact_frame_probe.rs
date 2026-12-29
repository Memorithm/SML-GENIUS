//! Source-only joint fact frame training and evaluation. No answer admission.
use serde::Deserialize;
use sml_tutor::episodic::operations::extended::ir::characterization::{
    learned_fact_frame::{FactFrame, FactFrameLearner, FactLesson},
    learned_span::{ByteSpan, SpanLearner, SpanLesson},
};
use std::io::{BufRead, Read};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    document: usize,
    text: String,
    #[serde(default)]
    anchors: Option<[Vec<[usize; 2]>; 4]>,
    #[serde(default)]
    frames: Option<Vec<FactFrame>>,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut reqs = vec![];
    let mut input = std::io::stdin().lock();
    for _ in 0..257 {
        let mut line = String::new();
        let n = (&mut input).take(131_073).read_line(&mut line)?;
        if n == 0 {
            break;
        }
        if n > 131_072 || reqs.len() >= 256 {
            return Err("bounded input".into());
        }
        reqs.push(serde_json::from_str::<Request>(&line)?);
    }
    let mut ids = std::collections::BTreeSet::new();
    if reqs
        .iter()
        .any(|r| !ids.insert(r.document) || r.anchors.is_some() != r.frames.is_some())
    {
        return Err("duplicate split or missing fit labels".into());
    }
    let span: Vec<_> = reqs
        .iter()
        .filter_map(|r| {
            r.anchors.as_ref().map(|anchors| SpanLesson {
                document: r.document,
                question: false,
                text: &r.text,
                anchors: std::array::from_fn(|i| {
                    anchors[i]
                        .iter()
                        .map(|s| ByteSpan {
                            start: s[0],
                            end: s[1],
                        })
                        .collect()
                }),
            })
        })
        .collect();
    let m = SpanLearner::fit(&span).map_err(|e| format!("span fit {e:?}"))?;
    eprintln!(
        "span_features={} pairs={} updates={} missing={} support={:?}",
        m.feature_count(),
        m.fit_pairs,
        m.updates,
        m.unrepresentable_anchors,
        m.fit_support
    );
    let joint: Vec<_> = reqs
        .iter()
        .filter_map(|r| {
            r.frames.as_deref().map(|frames| FactLesson {
                document: r.document,
                text: &r.text,
                frames,
            })
        })
        .collect();
    let j = FactFrameLearner::fit(&m, &joint)?;
    eprintln!(
        "joint_fit_docs={} labels={} representable={} pairs={} updates={}",
        j.fit_docs, j.fit_labels, j.representable, j.pairs, j.updates
    );
    for r in reqs.iter().filter(|r| r.anchors.is_none()) {
        let x = j.rank(&m, &r.text)?;
        assert!(!x.admissible);
        println!("{}", serde_json::json!({"index":r.document,"report":x}));
    }
    Ok(())
}
