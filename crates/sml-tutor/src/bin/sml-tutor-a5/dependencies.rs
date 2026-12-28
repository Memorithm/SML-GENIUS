//! Explicit research calls, always replayed from the unmodified premise.
use super::{decisions, pinned, Result, USAGE};
use sml_tutor::episodic::operations::extended::ir::characterization::dependencies::{Model, Use};
use sml_tutor::episodic::operations::extended::ir::characterization::necessity::{
    Policy, Selector,
};
use std::ffi::OsString;

pub(super) fn run(args: &[OsString]) -> Result<()> {
    let [cmd, labels, pin, docs, doc_pin, mode, tail @ ..] = args else {
        return Err(USAGE.into());
    };
    let m = Model::fit(std::str::from_utf8(&pinned(labels, pin, 1 << 20)?)?)
        .map_err(|e| format!("dependency lesson {e:?}"))?;
    let usage: Use = serde_json::from_value(serde_json::Value::String(
        mode.to_str().ok_or(USAGE)?.to_owned(),
    ))?;
    if matches!(
        cmd.to_str(),
        Some("--numeric-dependencies-guard" | "--numeric-dependencies-guard-replay")
    ) {
        let [prior, key, policy, extra @ ..] = tail else {
            return Err(USAGE.into());
        };
        let trace = match (cmd.to_str(), extra) {
            (Some("--numeric-dependencies-guard"), []) => None,
            (Some("--numeric-dependencies-guard-replay"), [path, pin]) => {
                Some(pinned(path, pin, 128 << 20)?)
            }
            _ => return Err(USAGE.into()),
        };
        let policy: Policy = serde_json::from_value(serde_json::Value::String(
            policy.to_str().ok_or(USAGE)?.to_owned(),
        ))?;
        let selector = Selector::fit(std::str::from_utf8(&pinned(prior, key, 1 << 20)?)?, policy)
            .map_err(|e| format!("necessity lesson {e:?}"))?;
        let requests = pinned(docs, doc_pin, 128 << 20)?;
        return decisions(&requests, trace, |d| {
            Ok(serde_json::to_vec(&m.protect(
                &d.question,
                &d.passage,
                usage,
                &selector,
            ))?)
        });
    }
    let (budget, trace) = match (cmd.to_str(), tail) {
        (Some("--numeric-dependencies"), []) => (None, None),
        (Some("--numeric-dependencies-replay"), [path, pin]) => {
            (None, Some(pinned(path, pin, 128 << 20)?))
        }
        (Some("--numeric-dependencies-inventory"), [n]) => {
            (Some(n.to_str().ok_or(USAGE)?.parse::<usize>()?), None)
        }
        (Some("--numeric-dependencies-inventory-replay"), [n, path, pin]) => (
            Some(n.to_str().ok_or(USAGE)?.parse::<usize>()?),
            Some(pinned(path, pin, 128 << 20)?),
        ),
        _ => return Err(USAGE.into()),
    };
    let requests = pinned(docs, doc_pin, 128 << 20)?;
    decisions(&requests, trace, |d| match budget {
        Some(n) => Ok(serde_json::to_vec(&m.inventory(
            &d.question,
            &d.passage,
            usage,
            n,
        ))?),
        None => Ok(serde_json::to_vec(&m.select(
            &d.question,
            &d.passage,
            usage,
        ))?),
    })
}
