# NIR-03 connection to the A26 episodic vote path

Accepted base: `0d093ffe1691a7d72c6499f7fd05dd332db6e9a8`, including NIR-03
(#1368) and R3/Witness (#1369). This is an opt-in connection candidate, not an
activation by default, model promotion, ANF replacement, or speed claim.

## Executable connection

The checked native entry point is `sml-tutor-a5 --a26-nir-read IMAGE PIN EPISODIC PIN JOURNAL TENANT_PIN`.
The ordinary checked episodic NLI branch now has an explicit alternate signed
three-class vote reducer. Existing symbolic decisions, retrieval, provenance,
unknown and terminal refusals retain authority; the cache stores only the
three signed 32-bit scores (12 payload bytes). There is no persistent storage,
no semantic override and no hidden fallback on an adapter error. Both private
image pins are checked before construction. The user-supplied tenant pin must
be nonzero and is a namespace binding, not an authentication mechanism.

A canonical scope binds both images, encoded judge, tenant, journal observation
sequence, and reset epoch. Every observation or reset activates the new scope;
no hit from an older scope is reused. The one-entry/12-byte payload limit is a
bounded diagnostic choice, not a measured optimal retention policy or total
RSS. The original checked reader remains the rollback/control and is unchanged
with respect to opting into NIR. The evidence and retrieval corrections in the
grouped lot are described separately in `SML-TUTOR-DEEP-EVIDENCE-AUDIT.md`.

## Reproducible tests and limits

`cargo test --locked --offline -p sml-tutor --test episodic_cli` includes a
real native-command paired synthetic test using `--episodic-nir-probe`;
this isolated probe refuses use of the real A26 CLI without the proper image.
The paired output is identical for the same synthetic SME and journal apart
from the explicit NIR receipt on stderr: two vote reductions/rebuilds, no
cross-reset hits, one symbolic path and one no-evidence path. Additional tests
check same-scope reuse, input/identity/resource refusal and exact score parity.
Full Rust 1.89.0 workspace: 3,929 passed, 0 failed, 22 ignored; strict Clippy
and formatting passed. No private weights or evaluation examples are committed.

These are synthetic executable-path controls. A real A26 read, benefits from
same-generation reuse, RSS, end-to-end speed, retrieval or language scores,
and validity on an independent panel remain unqualified. HANS often resets
conversation state between examples: zero cache reuse there is plausible and
must not be obscured by a warm microbenchmark. The next physical gate compares
baseline and opt-in at equal verified image, input, budgets and source revision,
including exact outputs/evidence, errors, reductions, rebuilds/hits, time and
memory. Do not default-enable this route or change weights before that gate.
