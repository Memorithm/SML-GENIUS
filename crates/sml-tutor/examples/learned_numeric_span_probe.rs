//! Diagnostic training and source-only proposal replay. No production admission.
use serde::Deserialize;
use sml_tutor::episodic::operations::extended::ir::characterization::learned_joint::{
    JointLearner, RelationLabel, RelationLesson,
};
use sml_tutor::episodic::operations::extended::ir::characterization::learned_relation::compose;
use sml_tutor::episodic::operations::extended::ir::characterization::learned_relation_witness::{
    judge, read as witness_read,
};
use sml_tutor::episodic::operations::extended::ir::characterization::learned_span::{
    ByteSpan, SpanLearner, SpanLesson,
};
use std::io::{BufRead, Read};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Part {
    document: usize,
    question: bool,
    text: String,
    #[serde(default)]
    anchors: Option<[Vec<[usize; 2]>; 4]>,
    #[serde(default)]
    relation_labels: Option<Vec<RelationLabel>>,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mode = std::env::args().nth(1);
    let goal_join = mode.as_deref() == Some("--goal-join");
    let fact_spans = mode.as_deref() == Some("--fact-spans");
    let goal_profile = mode.as_deref() == Some("--goal-profile");
    let goal_spans = mode.as_deref() == Some("--goal-spans") || goal_profile || goal_join;
    let relations = mode.as_deref() == Some("--relations");
    let witness = mode.as_deref() == Some("--witness");
    let joint = mode.as_deref() == Some("--joint") || witness;
    if mode.is_some() && !relations && !joint && !goal_spans && !fact_spans {
        return Err("unsupported mode".into());
    }
    let mut parts = Vec::new();
    let mut input = std::io::stdin().lock();
    for _ in 0..1025 {
        let mut line = String::new();
        let n = (&mut input).take(131_073).read_line(&mut line)?;
        if n == 0 {
            break;
        }
        if n > 131_072 || parts.len() >= 1024 {
            return Err("bounded input".into());
        }
        parts.push(serde_json::from_str::<Part>(&line)?);
    }
    if goal_spans
        && parts
            .iter()
            .any(|p| !p.question || p.relation_labels.is_some())
    {
        return Err("goal-slot diagnostic accepts only question spans".into());
    }
    if fact_spans
        && parts
            .iter()
            .any(|p| p.question || p.relation_labels.is_some())
    {
        return Err("fact-slot diagnostic accepts only passage spans".into());
    }
    let mut fit = Vec::new();
    let mut joint_fit = Vec::new();
    let mut split = std::collections::BTreeMap::new();
    let mut parts_seen = std::collections::BTreeSet::new();
    for p in &parts {
        if !parts_seen.insert((p.document, p.question)) {
            return Err("duplicate document part".into());
        }
        let kind = match (&p.anchors, &p.relation_labels) {
            (Some(_), None) => 0,
            (None, Some(_)) if joint => 1,
            (None, None) => 2,
            _ => return Err("incompatible fit label fields".into()),
        };
        if split
            .insert(p.document, kind)
            .is_some_and(|old| old != kind)
        {
            return Err("document split collision".into());
        }
        if let Some(anchors) = &p.anchors {
            fit.push(SpanLesson {
                document: p.document,
                question: p.question,
                text: &p.text,
                anchors: std::array::from_fn(|i| {
                    anchors[i]
                        .iter()
                        .map(|s| ByteSpan {
                            start: s[0],
                            end: s[1],
                        })
                        .collect()
                }),
            });
        }
        if let Some(labels) = &p.relation_labels {
            joint_fit.push(RelationLesson {
                document: p.document,
                question: p.question,
                text: &p.text,
                labels,
            });
        }
    }
    let m = SpanLearner::fit(&fit).map_err(|e| format!("fit refused: {e:?}"))?;
    eprintln!(
        "features={} pairs={} updates={} missing={} support={:?}",
        m.feature_count(),
        m.fit_pairs,
        m.updates,
        m.unrepresentable_anchors,
        m.fit_support
    );
    let profile = if goal_profile {
        let g = SpanLearner::fit_goal(&fit).map_err(|e| format!("goal fit refused: {e:?}"))?;
        eprintln!(
            "goal_features={} pairs={} updates={} missing={} support={:?}",
            g.feature_count(),
            g.fit_pairs,
            g.updates,
            g.unrepresentable_anchors,
            g.fit_support
        );
        Some(g)
    } else {
        None
    };
    if joint {
        let j =
            JointLearner::fit(&m, &joint_fit).map_err(|e| format!("joint fit refused: {e:?}"))?;
        eprintln!("joint_features={} fit_rows={} positive_rows={} pairs={} updates={} exhausted_fit_parts={}",j.feature_count(),j.fit_rows,j.positive_rows,j.fit_pairs,j.updates,j.exhausted_fit_parts);
        for p in parts
            .iter()
            .filter(|p| p.anchors.is_none() && p.relation_labels.is_none())
        {
            let r = j
                .rank(&m, p.document, p.question, &p.text)
                .map_err(|e| format!("joint rank refused: {e:?}"))?;
            assert!(!r.admissible);
            let mut value = if witness {
                let read = witness_read(&p.text, p.question);
                let baseline: Vec<_> = r
                    .baseline
                    .iter()
                    .map(|x| judge(&read, &p.text, p.question, &x.candidate))
                    .collect();
                let learned: Vec<_> = r
                    .learned
                    .iter()
                    .map(|x| judge(&read, &p.text, p.question, &x.candidate))
                    .collect();
                let mut v = serde_json::to_value(r)?;
                v["local_witness"] = serde_json::to_value(&read)?;
                v["baseline_verdicts"] = serde_json::to_value(baseline)?;
                v["learned_verdicts"] = serde_json::to_value(learned)?;
                v
            } else {
                serde_json::to_value(r)?
            };
            value["index"] = p.document.into();
            value["source"] = if p.question {
                "question".into()
            } else {
                "passage".into()
            };
            println!("{}", serde_json::to_string(&value)?);
        }
        return Ok(());
    }
    for p in parts.iter().filter(|p| p.anchors.is_none()) {
        let proposals = m
            .propose(&p.text, true)
            .map_err(|e| format!("proposal refused: {e:?}"))?;
        if goal_spans || fact_spans {
            // The very same source-span lattice and fixed cap for all four
            // ordered source roles; ranking differs, never semantic admission.
            let prior = m
                .propose(&p.text, false)
                .map_err(|e| format!("prior refused: {e:?}"))?;
            let pack = |rows: Vec<_>| {
                rows.into_iter().map(|r:sml_tutor::episodic::operations::extended::ir::characterization::learned_span::SpanProposal|{
                assert!(!r.admissible);
                serde_json::json!({"field":r.field,"span":[r.span.start,r.span.end],"score":r.score})
            }).collect::<Vec<_>>()
            };
            let join = if goal_join {
                Some(sml_tutor::episodic::operations::extended::ir::characterization::goal_join::join(&p.text,&proposals))
            } else {
                None
            };
            let mut out = serde_json::json!({"index":p.document,"prior":pack(prior),"learned":pack(proposals),"admissible":false});
            if let Some(j) = join {
                out["goal_join"] = serde_json::to_value(j)?;
                out["closed_goal_review"]=serde_json::to_value(sml_tutor::episodic::operations::extended::ir::characterization::learned_relation_witness::closure::review_goal(&p.text))?;
            }
            if let Some(g) = &profile {
                let ranked = g
                    .propose(&p.text, true)
                    .map_err(|e| format!("goal profile refused: {e:?}"))?;
                out["profile"] = serde_json::Value::Array(pack(ranked));
            }
            println!("{}", out);
        } else if relations {
            let r =
                compose(&p.text, &proposals).map_err(|e| format!("composition refused: {e:?}"))?;
            eprintln!(
                "document={} question={} trials={} exhausted={} unresolved={} relations={}",
                p.document,
                p.question,
                r.trials,
                r.budget_exhausted,
                r.unresolved_scalar_spans,
                r.relations.len()
            );
            for candidate in r.relations {
                assert!(!candidate.admissible);
                let mut value = serde_json::to_value(candidate)?;
                value["index"] = p.document.into();
                value["source"] = if p.question {
                    "question".into()
                } else {
                    "passage".into()
                };
                println!("{}", serde_json::to_string(&value)?);
            }
        } else {
            for r in proposals {
                assert!(!r.admissible);
                println!(
                    "{} {} {} {} {} {}",
                    p.document,
                    u8::from(p.question),
                    r.field,
                    r.span.start,
                    r.span.end,
                    r.score
                );
            }
        }
    }
    Ok(())
}
