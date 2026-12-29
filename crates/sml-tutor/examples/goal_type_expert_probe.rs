//! Source-only typed goal expert experiment. No production admission.
use serde::Deserialize;
use sml_tutor::episodic::operations::extended::ir::characterization::goal_type_experts::{
    lexical_prior, GoalExperts, Label, Lesson,
};
use std::io::{BufRead, Read};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    index: usize,
    question: String,
    #[serde(default)]
    label: Option<Label>,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mode = std::env::args().nth(1);
    let scoped = matches!(
        mode.as_deref(),
        Some("--scope-profile" | "--scope-fit-audit")
    );
    let fit_audit = matches!(mode.as_deref(), Some("--fit-audit" | "--scope-fit-audit"));
    if mode.is_some() && !fit_audit && !scoped {
        return Err("unsupported mode".into());
    }
    let mut reqs = vec![];
    let mut input = std::io::stdin().lock();
    for _ in 0..513 {
        let mut line = String::new();
        let n = (&mut input).take(131_073).read_line(&mut line)?;
        if n == 0 {
            break;
        }
        if n > 131_072 || reqs.len() >= 512 {
            return Err("bounded input".into());
        }
        reqs.push(serde_json::from_str::<Request>(&line)?);
    }
    let mut ids = std::collections::BTreeSet::new();
    if reqs.iter().any(|r| !ids.insert(r.index)) {
        return Err("duplicate split identity".into());
    }
    let fit: Vec<_> = reqs
        .iter()
        .filter_map(|r| {
            r.label.map(|label| Lesson {
                document: r.index,
                question: &r.question,
                label,
            })
        })
        .collect();
    let model = GoalExperts::fit(&fit)?;
    let scope_model = if scoped {
        Some(GoalExperts::fit_scoped(&fit)?)
    } else {
        None
    };
    if let Some(g) = &scope_model {
        eprintln!("{}", serde_json::json!({"original":model,"scoped":g}));
    } else {
        eprintln!("{}", serde_json::to_string(&model)?);
    }
    for r in reqs.iter().filter(|r| {
        if fit_audit {
            r.label.is_some()
        } else {
            r.label.is_none()
        }
    }) {
        let prediction = model.propose(&r.question);
        assert!(!prediction.admissible);
        let mut out = serde_json::json!({"index":r.index,"prior":lexical_prior(&r.question),"proposal":prediction});
        if let Some(g) = &scope_model {
            out["scoped"] = serde_json::to_value(g.propose(&r.question))?;
        }
        if fit_audit {
            out["scope"] = "fit_diagnostic".into();
            out["label"] = serde_json::to_value(r.label)?;
        }
        println!("{}", out);
    }
    Ok(())
}
