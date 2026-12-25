# NIR-01: typed execution plans and bounded scheduler

Status: experimental, CPU only, called by no command. Code: `sml_runtime::native_exec`. Base: `53b755844e9741a092edc3ae419c42658ef87a3a`. Inventory: [NIR-00](SML-NIR-00-NATIVE-ENTRY-INVENTORY.md). **No speed-up is measured or claimed.** Weights, checkpoint formats and the A26 and A27 commands are unchanged.

## Contract

A `Plan` holds the operations of one task for one model digest and one memory digest. Each operation declares its operator, input identity, dependencies, ordering, backend class, output size and scratch bytes. Its identity is the SHA-256 of that declaration, so it is the same in every run. A dependency must already be in the plan, which excludes cycles.

```text
Requested -> Admitted -> Planned -> Submitted -> Completed -> Examined -> Committed
```

`Refused`, `Cancelled` and `Failed` can replace any later step, with one exception: `Submitted` leads only to `Completed`.

| Guarantee | Mechanism |
|---|---|
| Same records as the serial reference | Operators are pure functions of their order. Records are emitted in plan order, exactly one per operation |
| Memory in use is never released | A cancelled or stale operation keeps its reservation, and the outputs it reads stay counted, until the backend reports completion |
| Bounded memory and queues | Checked integer sums on declared bytes, maximum in flight, maximum live operations, retryable backpressure |
| No deadlock on memory | An operation starts only if all remaining work could still run one at a time within the budget |
| No indefinite wait | Oldest eligible work first. After `max_bypass` younger starts, a waiting operation blocks the younger ones |
| No stale publication | A generation change refuses all uncommitted work of the old one, even if the old one comes back |
| No duplicate commit | A second receipt, an unknown ticket or a wrong identity is refused without changing the state |
| No hidden fallback | A plan requiring a GPU is refused by a CPU scheduler |
| Ordered steps | A step of a recurrence starts after the previous step has been committed |

The examiner checks the generation, the size and the digest of an output. It does not judge the answer: that remains the role of the existing SML examiners.

## Qualification

- All dependency graphs of one to four operations, all fault combinations and all completion orders, under four memory and concurrency settings, against the serial reference.
- One cancellation or generation change at every point of these orders, for smaller graphs with faults and for four operations without.
- Two interleaved plans, 300 random pairs of plans under tight budgets, and 1 to 64 requested worker threads with uneven delays and panics.
- 24 composed ANF plans against an independent evaluation of their monomials.
- Checked episodic questions, scheduled and direct, before and after a correction.

Nineteen deliberate defects were introduced one at a time in a scratch copy, for example skipping the digest check or releasing memory on cancellation. The tests detected all of them. This was a one-off check, not a CI job. Review then found a defect that they missed: cancelling a plan stopped counting an uncommitted output still read by a submitted operation. It is fixed, and the invariant is now checked at every step of the exhaustive tests.

```bash
cargo test --locked -p sml-runtime native_exec
cargo test --locked -p sml-runtime --test native_exec_anf
cargo test --locked -p sml-tutor --test nir_episodic_paired
```

## Limits

- Budgets count declared bytes, not process memory. An operator that allocates more than it declares is not detected, except for its output.
- A committed output belongs to the caller, which must count it from then on.
- An operation that never returns blocks its plan and its reservation. There is no timeout, because releasing memory still in use would be worse.
- `run_threaded` notices a cancellation when an operation completes.
- Each start scans the live operations. The cost of a plan grows at least with the square of its size, so operations should be blocks, not gates.
- Commits are records returned to the caller. The scheduler writes nothing to CCOS.

## Rollback and next step

No command calls this module, so there is nothing to switch off. Removing `native_exec`, its tests and the development dependency of `sml-tutor` restores the previous state.

The connection to SML-GENIUS stays open, tracked in [issue 1365](https://github.com/Memorithm/SML-GENIUS/issues/1365). The episodic test shows that the contract fits the real reader, not that the reader uses it. [NIR-02](SML-NIR-02-OPERATOR-REGISTRY.md) adds the operator registry and WGPU. NIR-04 will connect `--a26-read` behind an explicit option and needs the private images.

## Synthèse française

NIR-01 ajoute un planificateur typé et un ordonnanceur borné, avec une exécution série comme témoin. Les tests parcourent tous les petits graphes et tous les ordres d'arrivée, avec pannes, annulations et changements de génération. Les réponses sont identiques à celles du témoin. Aucun gain de vitesse n'est mesuré ni annoncé, et aucune commande A26 ou A27 n'utilise encore ce chemin.
