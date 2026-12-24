# WIDE-JOINT-01 — bounded declared-basis ANF learning

Base `f4259dea58ef22c7b54ac44088bf62d1046f7cdd` (CSL-1 and its reviewed fixes).
Native entry points: `sml_core::anf_wide_joint_learn::fit_joint_wide_anf`,
`compare_wide_anf`, and `qualify_joint_candidate`. The learned output is the
existing `WideAnfGate`; the parent is borrowed, not mutated. There is no
new checkpoint format, default training route or production promotion.

This is exact streaming elimination over a **declared** set of Boolean
monomials, including a constant if declared. The fit admits only a full-rank,
consistent GF(2) system. It packs rows from native `LaneData` and retains at
most one pivot row per column; labels in invalid lanes are ignored. It refuses
ill-formed or dependent bases, inconsistent labels and exceeded budgets. After
export, it evaluates the fitted gate with the actual native executor against
TRAIN. DEV and a separately provided retention panel are compared against the
parent with *paired* corrections and losses. Strict DEV improvement and zero
losses in both panels are required; equal totals cannot mask regressions.
TEST is not an argument to the learner or qualification function.

Explicit limits include rows, feature references, conservative logical workspace
payload, feature ANDs, column scans, elimination word XORs, backsolve word
operations, native gate construction limits and export evaluation steps. Native
candidate gate payload is reported separately. The conservative workspace preflight also
bounds the constructor’s validation indices, canonical vector headers and
sparse transition map key/value payload, plus an upper bound on native
evaluation scratch, before allocating the exported basis. It intentionally
excludes retained gate payload and allocator/B-tree node overhead; the separate
gate limits bound representation size. A 4,096-variable single-monomial
negative control rejects the former insufficient workspace limit. Paired evaluation bounds rows,
number of gate calls, scratch words and logical evaluation steps. These are
algorithmic resource proxies, not allocator/RSS or physical time bounds.
Input provenance, independent panels and a production admission remain the
caller's responsibilities. No discovery of unknown monomial support or noisy
identification is asserted.

## Independent controls and convergence

- Native unit tests use fresh deterministic synthetic examples with fan-in
  16, 32, 64, 256, 1,024; six active monomials, full rank in a declared basis,
  separate TRAIN/DEV/retention/TEST. Test only after admission. Additional
  exhaustive 256 functions with three inputs, invalid-lane controls, rank loss,
  contradiction, duplicate and budget refusals, equal-score regression and a
  changed old domain veto.
- `sml-compose/tests/joint_wide_exact.rs` compares the actual CSL-1 `gf2` solver
  with the exact native streaming learner on the same row/feature basis. The
  identical full-rank native gate is required. In rank-deficient cases CSL-1
  can return a consistent representative, but the strict learner refuses it.
  This is a comparator, not a second composition runtime or a change to CSL-1.
- `sml-tutor/tests/anf_executor_attribution.rs` reopens a real Witness-success
  checkpoint and a real Compose fallback after bounded curricula, checks the
  historic bytes remain unchanged with the fallback enabled, and evaluates
  disjoint held-out rows. The Compose checkpoint uses the actual `Net::eval`
  path and re-examination; the historical checkpoint uses native ANF exam
  semantics. These are different from WIDE-ZERO-01's `WideAnfGate` pruning
  path. No combined timing or GPU improvement can be inferred.

The initial standalone native-module control recovered 3,933 of the parent
errors across 10,245 synthetic TEST rows and introduced no losses on the 5,015
retention rows where newly added terms were inactive. This tests identification,
not model quality, discovery or real-world retention. The native workspace and
CI must independently qualify the candidate before merge. A future unified
executor must preserve the checkpoint representation and show which executor
actually handles each model before attributing combined acceleration.
