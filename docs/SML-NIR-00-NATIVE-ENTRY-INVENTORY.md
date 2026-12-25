# NIR-00: native entry points, contracts, fixtures and budgets

Inventory for the [native inference runtime roadmap](https://github.com/Memorithm/SML-GENIUS/blob/a865ad5/docs/SML-NATIVE-INFERENCE-RUNTIME-ROADMAP.md), read on 2026-12-25 at revision `53b755844e9741a092edc3ae419c42658ef87a3a`. `main` had not moved since the roadmap was written. This page comes from reading the source. It measures nothing.

## The A26 answer path

`sml-tutor-a5 --a26-read IMAGE PIN EPISODIC PIN JOURNAL`, in `crates/sml-tutor/src/bin/sml-tutor-a5/native.rs`:

| Step | Code | Property that a runtime must keep |
|---|---|---|
| Select the profile | `a26`, `checked_a26` | Both pins are mandatory. The six-argument form is an explicit baseline, not the same configuration |
| Open the images | `Engine::open`, `Image::open` | Digests are verified before the first answer |
| Read the journal | `stream` | Strictly ordered: an observation changes the memory seen by every later question |
| Answer first | `Conversation::ask_checked` | Read-only on the conversation. `Refused` is final, `Unknown` lets the next reader try |
| Fall back | `Native::answer` | Needs `&mut self`: CCOS selection, facets, file reads, then experts or generator |
| Experts | `image.experts.predict` | POSIT inference, only for a hypothesis (`N` row) |

Consequence: questions between two observations can run concurrently on the first reader. The fallback cannot without a separate study of its mutable state. That study belongs to NIR-04.

## What already exists

| Need | Existing owner | Decision |
|---|---|---|
| Gate-bank evaluation | `sml_core::pvp6_executor::Pvp6Bank` | Reused as is by NIR-01 |
| Factored DAG and wide ANF | `sml_core::anf_native_program`, used by `sml_tutor::native_executor` and the episodic operations | Kept. Candidate operator for NIR-02 |
| Portable GPU ANF | `sml_native_kernels::portable_anf` | Kept. NIR-02 registers it, nothing to rewrite |
| Architecture choice | `Pvp6Workload::select` | Kept. Its result is marked diagnostic only |
| Expert routing | `pvp6_sbg_routing`, `pvp6_sbg_atlas`, `pvp6_sbg_coupled` | Kept. Synchronous, one state at a time |
| Logical event agenda | `sml_core::async_sparse` | Different role: orders model events in logical time, no dependency, memory budget or concurrency |
| Lesson scheduling | `sml_tutor::scheduler`, `resources`, `executor` | Different role: orders training lessons, leases whole machines, runs independent closures. No dependency, output reservation or generation |
| Checkpoint generations | `sml_core::generation_store` | Kept. Files on disk, not derived state |
| Weight pages in RAM | `sml_runtime::ram`, `cycloid_*` | Kept. Same crate as NIR-01, separate modules |
| Durable memory | `sml_tutor::ccos` and pinned CCOS-Enterprise `36b2092` | Kept. The runtime only receives the digest of a snapshot |
| Content identity | `sml_core::tutor::hash` | Reused for identities and receipts |

No existing module plans dependent operations under a byte budget. That is the only gap filled by [NIR-01](SML-NIR-01-EXECUTION-SCHEDULER.md).

## Ownership

`sml-runtime` owns plans and scheduling. `sml-core` owns operators and their semantics. `sml-tutor` owns the A26 readers, their admission rules and their answers. The runtime does not depend on `sml-tutor`.

Contracts defined outside this repository were not read: SciRust, FLAT-ATTENTION and NNIS (PVP kernels), ElasticXxx (resource policy) and RemoteOps (physical admission). CCOS-Enterprise was read only through its use in `sml-tutor`. NIR-01 needs none of them. NIR-02 needs the first three, NIR-03 needs CCOS-Enterprise and NIR-05 needs RemoteOps.

## Frozen fixtures

| Fixture | Identity | Independent control |
|---|---|---|
| PVP6 task contract v1 | SHA-256 `feb1a144…25fd`, `scripts/check-pvp6-fixture.sh` | Existing, unchanged |
| Composed ANF corpus: 24 plans of 10 blocks, 100 addresses, 1024-bit domain | `f6e91747…ec0c`, `crates/sml-runtime/tests/native_exec_anf.rs` | Direct evaluation of the monomial lists |
| Bilingual dated questions, before and after a correction | `crates/sml-tutor/tests/nir_episodic_paired.rs` | Direct `ask_checked` call, complete outcome compared |
| Real A26 and episodic images | Pins in `scripts/episodic/check.sh` | Private, not available here. Required for NIR-04 |

The synthetic episodic image has zero votes: it exercises dated memory and operations, not learned comprehension.

## Frozen control and budgets

The control is the serial reference, one operation at a time in plan order. For NIR-04 it becomes the five-argument `--a26-read` command.

| Budget | ANF corpus | Episodic questions |
|---|---:|---:|
| Declared outputs and scratch | 16 KiB | 12 KiB |
| Operations in flight | 1, 4, 16 | 4 |
| Live operations | 64 | 4 |
| Workers | 1, 4, 4 | 2, 3 |

These budgets test correctness under pressure. They are not deployment settings. Latency budgets will be declared before the NIR-04 and NIR-05 measurements.
