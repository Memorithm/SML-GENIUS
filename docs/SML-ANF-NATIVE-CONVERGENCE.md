# Native ANF convergence R1 / Convergence ANF native R1

R1 is an opt-in execution contract, not a second learner or checkpoint format.
It preserves mathematical semantics and attribution of the existing learners:

- WIDE-JOINT-01 produces a `WideAnfGate` on a declared basis; native execution
  consumes that gate without reconstructing the function.
- CSL-1 produces a factored `Net`; each reachable node lowers into native
  two-input truth-table operations or a bounded local wide ANF gate. No global
  exponential expansion of the DAG is performed. Local LUT inputs that point
  to the same signal are collapsed before their Möbius transform.
- Historical Witness checkpoints decode exactly as before. Both Witness and
  Compose can be re-examined through `reexamine_math_native` without changing
  stored bytes, promotion, learning behavior, or the default examination path.
- Wide operations reuse the existing exact unconditional, zero-subtree, and
  adaptive evaluation policies. Factored operations retain their original
  dependency order. A shared caller-owned scratch buffer covers live signals
  plus the largest wide operation's scratch; packed evaluation allocates no
  memory. Limits are logical payload bounds, not allocator/RSS measurements.

## Verification

`cargo test --locked -p sml-core anf_native_program` verifies all 16 binary
truth tables (including asymmetric ones), a mixed packed wide/factored path,
exact pruning, and rejection of invalid forward references and budgets.
`cargo test --locked -p sml-tutor --test anf_native_convergence` trains and
reopens both checkpoint types, compares exact re-examination against the
historical path, exercises adaptive/unconditional policies and budget refusal,
and verifies that the knowledge store is unchanged.
`cargo test --locked -p sml-core --test anf_joint_native_convergence` fits a
1,024-input gate on a declared basis and executes that exact export followed
by a factored node, with 1,024 separate synthetic rows.
`cargo test --locked -p sml-tutor --lib native_executor::tests` checks
all local three-input LUT tables, both unique and repeated input signals,
against the original scalar DAG evaluator, and compiler budget refusal.

These are CPU synthetic mathematical and persistence checks. They do not prove
throughput improvements for SML-Genius inference, a unified learning algorithm,
quality gains, physical GPU execution or training. GPU lowering and end-to-end
Tutor/model learning validation require separate exact equivalence and hardware
qualification. Preserve existing checkpoint formats until that qualification.

En français : un seul contrat d'exécution GF(2), deux provenances de formation
conservées, circuits factorisés sans expansion globale, évaluations exactes et
bornées. Aucun changement de poids, de format, de comportement par défaut, ni
revendication de performance GPU ou de qualité du modèle dans ce lot.
