# Langlands ANF 01 — reversible order of sparse byte inputs

Exploratory protocol fixed before scoring. Base SML commit
`0716e0068d377a0195109789038cb0e265e5a959`, Rust 1.89.0, local CPU.
No change to the default predictor, deployed weights, production policy or existing
held-out suites. Roll back by omitting the optional training step and using the
original model with its original sparse readout.

## Hypothesis

A local reversible permutation can improve which information survives backoff
when a full ANF address is rare. The inspiration is the support and permutation
contract of [IsGate](https://github.com/constantterm/gln/blob/9924a353b78b2920c20fdf585ae0e302d6206451/GaussianModel/Foundations/ChargedBits/Defs.lean#L10-L14)
in the anonymous Lean archive (29 December 2026). Only the two-wire swap is
used. No claim about the other fields of Charges or transfer of a theorem.

Compare original and reordered sparse readouts of one trained CharAnfModel.
Try adjacent SWAP gates from high to low address bits, at most four sweeps.
Accept only a strict improvement of TRAIN leave-one-out loss of the hierarchical
predictor (alpha 4, microbit rounding), without increasing observed prefix count.
Remap the dense histogram with the inputs. Dense probabilities and dense argmax
must be invariant. Use the existing sparse fit and inference functions in both
arms. Same input wires, gate count, alpha, number of lookups and training data.
Account for additional training time separately.

## Frozen data and comparisons

Source [constantterm/gln](https://github.com/constantterm/gln/tree/9924a353b78b2920c20fdf585ae0e302d6206451)
under its [Apache 2.0 license](https://github.com/constantterm/gln/blob/9924a353b78b2920c20fdf585ae0e302d6206451/LICENSE).
Use local bytes as inert data. No Lean execution, redistribution of source or weights.
Verify the two disjoint recursive import sets (649 Gaussian foundations and 551
Dedekind zeta modules). Exclude the 11 bridge modules. Drop import lines, strip
outer ASCII whitespace, require at least 256 bytes. Sort eligible modules by SHA-256
of the original bytes. One central 256-byte window per file with offset
floor((length - 256) / 2), no padding or overlap. Each window is its own lane.
No transitions between files. No raw or sampled duplicate across splits.

| split | slice, zero based | targets | SHA-256 of concatenated windows |
|---|---|---:|---|
| TRAIN | A [0,576) | 146880 | fa97faede93239509ce5111c089fcff68a83f897f7347c52db2ca457e3267e22 |
| VAL | A [576,640) | 16320 | b6b445a2bdd41a7cb5185595ef20606c3e6fe2d58f7bdda071fa40a90b55cf34 |
| EVAL | B [0,512) | 130560 | 8f0f00cb57edb1ed312b40fc0bf7afa716df9e4dea2d060653e1fc994fc70cea |

Seeds 0, 1, 2, lags 4, free gates 64, fan-in 6, 12 context bits, readout width
at most 16. One epoch of 16 proposals with the standard dense validation
checkpoint selection. Freeze the same snapshot for both arms. Secondary
history-only ablation uses 0 free gates, 0 epochs, seed 0. Report dense KT
(no backoff) and Witten–Bell order 4 on the identical lanes. No RNN training
or comparison. Score all EVAL windows, report per-block paired losses for
eight 64-lane blocks, exact 256-way top-1, fit time, scoring time, observed
contexts and process peak RSS. Warm both sparse predictors on VAL, alternate
arm order by seed. The same examples recur across seeds, not independent trials.

A candidate warrants follow-up if it improves aggregate EVAL bits/byte for each
main seed, wins on at least 6/8 blocks per seed, adds no contexts, preserves
dense output exactly and loses no more than 0.10 percentage point top-1 on any
main seed. Otherwise record an inconclusive or negative result. Do not select
an alternative from EVAL. These thresholds do not authorize deployment or
establish reasoning ability, language parity or throughput at scale.
