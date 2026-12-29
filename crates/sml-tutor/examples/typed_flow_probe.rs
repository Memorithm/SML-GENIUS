//! Source-only research probe. Does not read answers or write learner state.
use serde::Deserialize;
use sml_tutor::episodic::operations::extended::ir::characterization::typed_flow;
use std::io::{self, BufRead};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    index: usize,
    question: String,
    passage: String,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    for line in io::stdin().lock().lines() {
        let r: Request = serde_json::from_str(&line?)?;
        let start = std::time::Instant::now();
        let report = typed_flow::audit(&r.question, &r.passage);
        let ns = start.elapsed().as_nanos();
        let Some(f) = report else {
            println!(
                "{}",
                serde_json::json!({"index": r.index, "status": "inventory_refused", "admissible":false})
            );
            continue;
        };
        // Serialization is deliberately outside timed native computation.
        let j = serde_json::to_value(&f)?;
        let c = &j["closure"];
        let row = serde_json::json!({
            "index":r.index, "status":"source_transport", "elapsed_ns":ns,
            "slots":f.slots.len(), "unparsed":f.inventory.unparsed.len(),
            "observations":f.inventory.candidates.len(),
            "reconstructed":f.inventory.candidates.iter().filter(|x|x.candidate.is_some()).count(),
            "rate_verified":f.rates.verified.len(), "rate_edges":f.edges.len(),
            "unmatched_rate":f.unmatched_rate, "ambiguous_rate":f.ambiguous_rate,
            "prior_dependencies":f.prior_dependencies.len(),
            "combined_dependencies":f.combined_dependencies.len(),
            "additional_dependencies":f.combined_dependencies.difference(&f.prior_dependencies).count(),
            "direct":j["direct"],"bound_subgoals":c["bound_subgoals"],
            "path_search":j["path_search"],"goal_rates":j["goal_rates"],"untyped_verified_rates":j["untyped_verified_rates"],
            "budget_answer":c["budget"]["answer"],"state_answer":c["state"]["answer"],
            "transmitted":f.closure.transmitted, "matched_arithmetic":f.closure.matched_arithmetic,
            "matched_proposals":f.closure.matched_proposals, "admissible": f.admissible
        });
        println!("{row}");
    }
    Ok(())
}
