# SML-BCD/10 — intervention-ranked mutation search

Offline experimental ranking on TRAIN only. For each native trajectory
step, consider whether toggling a gate coefficient would toggle its gate
output in the current local address (the corresponding monomial is active).
For a state gate, compute the exact immediate readout effect of flipping
that one next-state coordinate while holding all other coordinates and
input fixed. For a readout coefficient the active monomial itself flips
the output. Count immediate corrected and harmed baseline output bits.

Rank by corrected minus harmed, then prefer readout on ties, then active
count and deterministic coefficient order. This is a local intervention
score, not an estimate of all future effects: recurrent dynamics and
joint mutations can invalidate a one-step ranking. Reserve at least one
slot for the earliest unselected coefficient in canonical order, including
zero-score or dormant coefficients. This reserve does not guarantee
coverage of every dormant term across repeated calls.

Use BCD-9's identical single/pair evaluation, TRAIN-only winner selection,
certification and strict DEV gate on the ordered pool. Validate every
supplied coordinate. No TEST access. Report ranking gate evaluations
separately, deduct them from the same joint budget, and refuse a panel
above 10 million ranking coefficient visits. The visit count excludes
sorting, local address extraction and allocation overhead. No new
dependencies or production integration.

Synthetic control: distractor gate precedes the useful readout in the
coefficient list. A two-trial fixed prefix cannot improve; the guided
pool with one exploration slot should find the readout constant flip.
Both use the same trial cap but ranking adds work. No claim of superiority
on matched total wall time. Test refusal of inadequate combined budget.

A dedicated hosted GitHub Actions workflow runs the BCD unit-test family,
the BCD-8 CSV example and formatting on BCD-related stacked PR changes.
This complements, never substitutes for, the required fmt/rust gates on
protected main. No self-hosted runner or secrets. Keep the workflow
unprivileged and do not claim a green check before execution completes.

Reproduce: cargo test --locked -p sml-core --lib boolean_causal_guided_learning

Mechanism panel: `cargo run --release -p sml-core --example
boolean_causal_guided_panel` compares the BCD-9 fixed prefix with BCD-10
guided search at identical pool (2, 3) and trial cap, eight seeds, on
parity, masked feedback, toggle and a two-step delayed copy, with a
two-bit fixture (12 coefficients). TEST is read only after selection;
total work includes ranking. First local run (2026-12-10, unattested):
guided differs only on parity at pool 2 (8/8 accepted vs 1/8, TEST errors
1305 vs 1572 summed over 8 x 64 episodes), identical elsewhere, including
the delayed task where neither arm helps; ranking adds 4608 gate
evaluations per trial (about 11 to 17 percent). The shuffled-order arm is
not in this panel because `learn_ordered_once` is crate-private.

Next: compare fixed, shuffled and guided pools on delayed effects,
multi-coefficient plateaus and independent larger networks, matching
total work including ranking. Add rotating exploration only with a
documented schedule and fresh held-out panels.
