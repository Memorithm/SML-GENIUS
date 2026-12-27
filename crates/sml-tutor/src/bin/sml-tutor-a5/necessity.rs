//! Private experiment. The only route here that can return a certified
//! calculation is inventory, which always verifies the unedited source.
use super::{decisions, load_bank, model, pinned, Document, PlanBank, Result, Selector, USAGE};
use serde::Serialize;
use sml_core::tutor::hash::Digest;
use sml_tutor::episodic::{
    operations::extended::ir::{
        characterization::{
            necessity::{Policy, Selection, Selector as Filter},
            Model,
        },
        Source,
    },
    text,
};
use std::{ffi::OsString, time::Instant};

#[derive(Serialize, PartialEq)]
struct Observation {
    value: Option<String>,
    operator: Option<&'static str>,
    program: Option<String>,
    citations: Vec<[usize; 2]>,
}

fn evaluate(bank: &PlanBank, sel: &Selector, q: &str, p: &str) -> Result<Observation> {
    let (a, program) = bank.predict(sel, q, p);
    let spans = text::sentences(p);
    let mut citations = vec![];
    if let Some(answer) = &a {
        for &i in &answer.evidence {
            let &(lo, hi) = spans.get(i).ok_or("citation")?;
            citations.push([lo, hi]);
        }
    }
    Ok(Observation {
        operator: a.as_ref().map(|a| a.operator),
        value: a.map(|a| a.text),
        program,
        citations,
    })
}

// Do not modify the question. No projections when a decision is missing,
// a quantity in the question was rejected, or the passage would be empty.
// Spaces preserve all original byte offsets but may change sentence boundaries.
fn project(p: &str, s: &Selection) -> Result<String> {
    if s.refusal.is_some() {
        return Ok(p.to_owned());
    }
    let mut candidate = p.as_bytes().to_vec();
    for x in &s.proposals {
        if x.required == Some(true) {
            continue;
        }
        let n = x.number;
        if x.required.is_none() || n.source == Source::Question {
            return Ok(p.to_owned());
        }
        p.get(n.start..n.end).ok_or("bad span")?;
        candidate[n.start..n.end].fill(b' ');
    }
    let edited = String::from_utf8(candidate)?;
    Ok(if edited.trim().is_empty() {
        p.to_owned()
    } else {
        edited
    })
}

pub(super) fn run(args: &[OsString]) -> Result<()> {
    let [cmd, labels, pin, requests, request_pin, mode, tail @ ..] = args else {
        return Err(USAGE.into());
    };
    let policy: Policy = serde_json::from_value(serde_json::Value::String(
        mode.to_str().ok_or(USAGE)?.into(),
    ))?;
    let fit = Instant::now();
    let f = Filter::fit(std::str::from_utf8(&pinned(labels, pin, 1 << 20)?)?, policy)
        .map_err(|e| format!("necessity labels {e:?}"))?;
    let fit_ns = fit.elapsed().as_nanos();
    let docs = pinned(requests, request_pin, 128 << 20)?;
    match tail {
        [roles, digest, budget] if cmd == "--numeric-necessity-inventory" => {
            let m = Model::fit(std::str::from_utf8(&pinned(roles, digest, 1 << 20)?)?)
                .map_err(|e| format!("roles {e:?}"))?;
            let gates = budget.to_str().ok_or(USAGE)?.parse::<usize>()?;
            decisions(&docs, None, |d| {
                Ok(serde_json::to_vec(&f.inventory(
                    &m,
                    &d.question,
                    &d.passage,
                    gates,
                ))?)
            })
        }
        [ops, op, bank, bp] if cmd == "--numeric-necessity-shadow" => {
            let sel = model(ops, op)?;
            let bank = load_bank(bank, bp)?;
            eprintln!("fit_ns={fit_ns}");
            decisions(
                &docs,
                None,
                |Document {
                     question: q,
                     passage: p,
                 }| {
                    if q.trim().is_empty()
                        || p.trim().is_empty()
                        || q.len() > 2048
                        || p.len() > 16384
                        || q.chars().chain(p.chars()).any(char::is_control)
                    {
                        return Err("source limits".into());
                    }
                    let at = Instant::now();
                    let selection = f.select(&q, &p);
                    let edited = project(&p, &selection)?;
                    let preprocess = at.elapsed().as_nanos();
                    let raw = evaluate(&bank, &sel, &q, &p)?;
                    let middle = at.elapsed().as_nanos();
                    let shadow = evaluate(&bank, &sel, &q, &edited)?;
                    let done = at.elapsed().as_nanos();
                    if p == edited && raw != shadow {
                        return Err("identity drift".into());
                    }
                    let row = serde_json::to_vec(&serde_json::json!({
                        "schema":"sml.astra.necessity.shadow.v1","selector":op.to_str(),"bank":bp.to_str(),
                        "selection":selection,"changed":p!=edited,"edited":Digest::of(edited.as_bytes()).to_hex(),
                        "raw":raw,"shadow":shadow,"admitted":false,"semantic_proof":false
                    }))?;
                    eprintln!(
                        "{preprocess} {} {} {}",
                        middle - preprocess,
                        done - middle,
                        at.elapsed().as_nanos()
                    );
                    Ok(row)
                },
            )
        }
        [] if cmd == "--numeric-necessity" => decisions(&docs, None, |d| {
            Ok(serde_json::to_vec(&f.select(&d.question, &d.passage))?)
        }),
        [trace, digest] if cmd == "--numeric-necessity-replay" => {
            decisions(&docs, Some(pinned(trace, digest, 128 << 20)?), |d| {
                Ok(serde_json::to_vec(&f.select(&d.question, &d.passage))?)
            })
        }
        _ => Err(USAGE.into()),
    }
}
