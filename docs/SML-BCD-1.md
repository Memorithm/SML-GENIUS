# SML-BCD/1 — joint lagged Boolean support

Experimental offline primitive extending BCD-0. No inference-time changes
or general causal discovery claim. All code is native Rust, with no added
dependencies.

The caller supplies at most 12 distinct (channel, lag) pairs. Channels are
bits 0..63 of packed observed input frames. Lags are 1..4096, with targets
stored separately. At target position t the feature at lag L reads t-L
within the same episode. The first max_lag rows of each episode are
discarded (or all rows for a shorter episode). No future input, current
target as feature, or cross-episode history is accessed. Caller remains
responsible for provenance and for excluding upstream leakage.

The local complete Boolean table is fitted jointly: missing addresses and
conflicting labels are explicit abstentions. A uniform-cube derivative
detects essential lagged features even when each has no marginal association.
The fitted table supports independent complete-panel confirmation without
refitting the original artifact. The API does not independently establish
panel independence.

Counts record discarded prefix and eligible rows. Runtime is O(R*n +
n*2^n) for fitting plus support enumeration, where R is eligible rows,
n is feature count. Working table storage O(2^n); no R-sized allocation.

Test fixture: x(t-2) XOR z(t-5), a third irrelevant channel, eight separate
episodes with all three-bit combinations. Check both dependencies, exact
ANF masks, prefix accounting, deterministic reordered fixture, altered
labels, truncated episodes, invalid lag/channel, duplicate feature and
episode shape. A reordered synthetic fixture is not independent evaluation.

Next: bounded generation of candidate feature sets, including joint
supports that cannot be found by marginal screening. Compare on frozen
lagged XOR, nonlinear conjunction, common-cause and hidden-state panels
before proposing any SML topology mutation. No automatic pruning.

Reproduce: cargo test --locked -p sml-core --lib boolean_causal_lag
