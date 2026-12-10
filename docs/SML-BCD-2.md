# SML-BCD/2 — bounded joint support discovery

Experimental offline Rust reference, no new dependencies. BCD-1 accepts
a fixed feature set; BCD-2 searches a declared pool of up to 64 distinct
(channel, lag) pairs, enumerating all subsets of orders 1 through at most 3
in deterministic cardinality/lexicographic order. No marginal filter:
failed singletons never eliminate pairs or triples.

All hypotheses see the same target rows after the maximum lag of the entire
pool, separately within each episode. Materialize at most 65,536 packed rows.
Accept only a complete consistent Boolean table with every selected
coordinate essential on the uniform cube. Return every such candidate,
not a privileged causal graph. Missing combinations, contradictory labels
and redundant supports have separate counters. Equal observational fits
are not resolved by the enumeration.

The deterministic search charge per hypothesis of order k is
(R + 2^k)(k + 1), where R is common row count. The charge is an abstract
work budget, not an instruction count or runtime measurement. Feature
projection into the initial packed rows is separate, bounded by
64 * 65,536 feature reads. A budget exhaustion returns complete=false;
partial results must not be interpreted as exhaustive. At maximum pool
size the three-order reference enumerates 43,744 candidate subsets.
No automatic activation or pruning, no inference/runtime changes.

Tests include balanced lagged XOR with a distractor, triple parity,
insufficient search budget and common horizon with short episodes.
These are synthetic mechanism checks only. The report retains the common horizon; confirm_candidate checks a frozen
candidate on a complete disjoint panel using that same horizon. Caller
must establish episode independence before intervention qualification.

Next: compare bounded candidate generation with this exhaustive control,
including ambiguous observational fits and sparse high-dimensional parity.
Then perform interventions on cloned recurrent states in BCD-3.
No claim of general causal identification or scalability to SML-25B.

Reproduce: cargo test --locked -p sml-core --lib boolean_causal_search

Mechanism panel (no timing): `cargo run --release -p sml-core --example
boolean_causal_support_search` prints one CSV row per (seed, task) over
four seeds: lagged XOR with distractors, triple parity, a pure-noise null
and a deliberately short budget. Discovery and confirmation use disjoint
generated panels; confirmation reuses the reported common horizon. Workflow
`sml-bcd-search-panels.yml` asserts: true support found and confirmed on
XOR/parity, zero candidates on the null, complete=false on the short budget.
Synthetic checks only; the pool contains the true pairs by construction.
