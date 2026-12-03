# SML-BCD/6 — reversible training / serving separation

Offline lifecycle primitive, not an autonomous learner or deployed
SML-TUTOR integration. Native Rust, no added dependency.

Preserve a complete training artifact T with all original wired inputs.
Derive a separate frozen serving artifact S with BCD-5. Local full-table
equivalence certifies the current pair, not future training equivalence.

A coefficient-only proposal must retain the exact training wiring,
state width and input width. Stage the proposal by pruning and certifying
its candidate before exposing either artifact. Explicit commit checks
both generation and exact base training network, rejects stale proposals,
and publishes the pair together in memory. An invalid proposal leaves
the pair unchanged. No disk transaction or concurrent serving swap is
implemented here.

A dormant input absent from S stays in T, so a later coefficient update
can make it essential again. Tests stage such an update, verify that the
old serving artifact is unchanged, commit the update, then reverse it.
Also reject stale, different-base and rewired proposals.

Independent learning quality acceptance is the caller's responsibility.
This primitive neither proposes coefficients nor claims that reactivation
improves prediction. Keeping two networks and a staged base copy increases
training-side storage. Report per-artifact coefficient payload and declared
reads separately; do not infer aggregate RAM savings.

Next: attach an independent train/validation acceptance gate and bounded
native learning experiments, compare against the original unpruned
learner, qualify persistent publication, then consider SML-TUTOR.

Reproduce: cargo test --locked -p sml-core --lib boolean_causal_plasticity
