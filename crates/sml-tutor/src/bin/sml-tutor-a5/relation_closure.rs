//! Explicit A5 source-only relation closure diagnostic. No raw text, answers,
//! automatic promotion, or implicit fallback to accepted model behavior.
use serde::Deserialize;
use sml_core::tutor::hash::Digest;
use sml_tutor::episodic::operations::extended::ir::characterization::{
    relation_algebra::Context,
    relation_algebra_exact::{self, Limits, Refusal},
    relation_closure_examiner, source_custody,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs::File,
    io::{BufWriter, Read, Write},
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    question: String,
    passage: String,
}
type Supports = BTreeMap<(usize, usize, usize, usize), BTreeSet<Vec<usize>>>;
fn canonical(cs: &[Context]) -> Supports {
    let mut out = Supports::new();
    for c in cs {
        for d in &c.dependencies {
            out.entry((c.goal, c.anchor, d.quantity_vertex, d.observation))
                .or_default()
                .extend(d.evidence_alternatives.iter().cloned());
        }
    }
    out
}
fn digest(c: &Supports) -> super::Result<String> {
    Ok(Digest::of(&serde_json::to_vec(&c.iter().collect::<Vec<_>>())?).to_hex())
}
pub(super) fn run(args: &[OsString]) -> super::Result<()> {
    let [path, pin, bytes, rows, source_bytes, matched_products, extended_products, terms, evidence, contexts, out_supports, out_ids, examiner_steps] =
        args
    else {
        return Err("expected DEV SHA MAX_FILE_BYTES MAX_ROWS MAX_SOURCE_BYTES MATCHED_PRODUCTS EXTENDED_PRODUCTS TERMS_PER_RELATION EVIDENCE_IDS_PER_RELATION OUTPUT_CONTEXTS OUTPUT_SUPPORTS OUTPUT_EVIDENCE_IDS EXAMINER_STEPS".into());
    };
    let n =
        |s: &OsString| -> super::Result<usize> { Ok(s.to_str().ok_or("invalid budget")?.parse()?) };
    let pin = pin.to_str().ok_or("invalid pin")?;
    let (max_size, max_rows, max_source_bytes) = (n(bytes)?, n(rows)?, n(source_bytes)?);
    let limits = Limits {
        products: n(matched_products)?,
        terms_per_relation: n(terms)?,
        evidence_ids_per_relation: n(evidence)?,
        output_contexts: n(contexts)?,
        output_supports: n(out_supports)?,
        output_evidence_ids: n(out_ids)?,
    };
    let extended = n(extended_products)?;
    let examiner_steps = n(examiner_steps)?;
    if extended < limits.products {
        return Err("extended work envelope smaller than primary".into());
    }
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err("not a regular input".into());
    }
    let mut raw = Vec::new();
    file.take(
        u64::try_from(max_size)?
            .checked_add(1)
            .ok_or("size overflow")?,
    )
    .read_to_end(&mut raw)?;
    if raw.len() > max_size || Digest::of(&raw).to_hex() != pin {
        return Err("roster bytes/pin mismatch".into());
    }
    let mut roster = Vec::<Row>::new();
    for l in std::str::from_utf8(&raw)?.lines() {
        if roster.len() == max_rows {
            return Err("row budget exceeded".into());
        }
        roster.push(serde_json::from_str(l)?);
    }
    if roster.is_empty() {
        return Err("empty roster".into());
    }
    let mut out = BufWriter::new(std::io::stdout().lock());
    let mut counts = BTreeMap::<&str, usize>::new();
    let mut sums = BTreeMap::<&str, u128>::new();
    for (i, row) in roster.iter().enumerate() {
        let qsha = Digest::of(row.question.as_bytes()).to_hex();
        let psha = Digest::of(row.passage.as_bytes()).to_hex();
        let r = match source_custody::audit(&row.question, &row.passage, max_source_bytes) {
            Ok(r) => r,
            Err(e) => {
                *counts.entry("source_refusal").or_default() += 1;
                writeln!(
                    out,
                    "{}",
                    serde_json::json!({"ordinal":i+1,"question_sha256":qsha,"passage_sha256":psha,"source_refusal":e,"admissible":false,"semantic_verified":false})
                )?;
                continue;
            }
        };
        let Some(g) = r.pipeline.source_graph.as_ref() else {
            *counts.entry("graph_unavailable").or_default() += 1;
            writeln!(
                out,
                "{}",
                serde_json::json!({"ordinal":i+1,"question_sha256":qsha,"passage_sha256":psha,"graph_available":false,"admissible":false,"semantic_verified":false})
            )?;
            continue;
        };
        *counts.entry("graph_available").or_default() += 1;
        for (key, value) in [
            (
                "goal_dependencies_exhausted",
                r.pipeline
                    .goal_dependencies
                    .as_ref()
                    .is_some_and(|x| x.budget_exhausted),
            ),
            (
                "goal_binding_exhausted",
                r.pipeline
                    .goal_binding
                    .as_ref()
                    .is_some_and(|x| x.budget_exhausted),
            ),
            (
                "goal_referent_unresolved",
                r.custody.goal_referent_unresolved,
            ),
        ] {
            if value {
                *counts.entry(key).or_default() += 1;
            }
        }
        let old = r
            .pipeline
            .relation_algebra
            .as_ref()
            .ok_or("missing native algebra")?;
        let primary = relation_algebra_exact::audit(g, limits);
        let primary_fixed = primary.fixed_point;
        let primary_products = primary.products;
        let widened =
            primary.refusal == Some(Refusal::ResourceExhausted) && extended > limits.products;
        let new = if widened {
            relation_algebra_exact::audit(
                g,
                Limits {
                    products: extended,
                    ..limits
                },
            )
        } else {
            primary
        };
        let check = relation_closure_examiner::verify(g, &new, examiner_steps);
        if old.budget_exhausted {
            *counts.entry("old_exhausted").or_default() += 1;
        }
        if old.malformed {
            *counts.entry("old_malformed").or_default() += 1;
        }
        if primary_fixed {
            *counts.entry("primary_fixed").or_default() += 1;
        }
        if widened {
            *counts.entry("extended_attempt").or_default() += 1;
        }
        if new.fixed_point {
            *counts.entry("new_fixed").or_default() += 1;
        }
        if check.reachability_and_minimality_verified {
            *counts.entry("verified").or_default() += 1;
        } else {
            *counts.entry("unverified").or_default() += 1;
        }
        for (k, v) in [
            ("primary_products", primary_products),
            ("old_products", old.products),
            ("examiner_steps", check.steps),
            ("verified_pairs", check.verified_pairs),
            ("verified_supports", check.verified_supports),
        ] {
            *sums.entry(k).or_default() += v as u128;
        }
        if widened {
            *sums.entry("extended_products").or_default() += new.products as u128;
        }
        let oc = canonical(&old.contexts);
        let nc = canonical(&new.contexts);
        let (mut gain, mut loss, mut undominated) = (0, 0, 0);
        if check.reachability_and_minimality_verified {
            gain = nc.keys().filter(|k| !oc.contains_key(k)).count();
            loss = oc.keys().filter(|k| !nc.contains_key(k)).count();
            if !old.budget_exhausted && !old.malformed {
                *counts.entry("both_report_complete_verified").or_default() += 1;
                if oc == nc {
                    *counts.entry("identical_canonical").or_default() += 1;
                } else {
                    *counts.entry("different_canonical").or_default() += 1;
                }
                for (k, ts) in &oc {
                    for t in ts {
                        if !nc
                            .get(k)
                            .is_some_and(|xs| xs.iter().any(|a| a.iter().all(|i| t.contains(i))))
                        {
                            undominated += 1;
                        }
                    }
                }
                if gain > 0 {
                    *counts
                        .entry("additional_reachable_rows_old_report_complete")
                        .or_default() += 1;
                }
                for (k, v) in [
                    ("additional_reachable_pairs_old_report_complete", gain),
                    ("old_missing_pairs", loss),
                    ("old_support_not_dominated", undominated),
                ] {
                    *sums.entry(k).or_default() += v as u128;
                }
            } else {
                *counts.entry("new_verified_old_refusal").or_default() += 1;
                *sums.entry("new_pairs_old_refusal").or_default() += check.verified_pairs as u128;
            }
        }
        writeln!(
            out,
            "{}",
            serde_json::json!({"ordinal":i+1,"question_sha256":qsha,"passage_sha256":psha,"exact_replay_verified":r.custody.exact_replay_verified,"edges":g.edges.len(),"vertices":g.vertices.len(),"old_report_complete":!old.budget_exhausted&&!old.malformed,"primary_fixed":primary_fixed,"extended_attempt":widened,"new_fixed":new.fixed_point,"closure_rounds":new.closure_rounds,"new_refusal":new.refusal,"examiner":check,"old_pairs":oc.len(),"new_pairs":if check.reachability_and_minimality_verified{Some(nc.len())}else{None},"additional_pairs":gain,"old_missing_pairs":loss,"old_support_not_dominated":undominated,"old_digest":digest(&oc)?,"new_digest":if check.reachability_and_minimality_verified{Some(digest(&nc)?)}else{None},"semantic_verified":false,"admissible":false})
        )?;
    }
    writeln!(
        out,
        "{}",
        serde_json::json!({"complete":true,"rows":roster.len(),"input_sha256":pin,"limits":limits,"extended_products":extended,"examiner_step_budget":examiner_steps,"counts":counts,"sums":sums,"semantic_verified":false,"admissible":false})
    )?;
    out.flush()?;
    Ok(())
}
