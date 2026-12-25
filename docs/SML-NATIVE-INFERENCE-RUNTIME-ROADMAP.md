# SML native inference runtime — engineering roadmap

**Status:** proposed research and engineering programme; no implementation, acceleration or model-quality result is implied.
**Date:** 2026-12-25.
**Reference:** SML-GENIUS main `53b755844e9741a092edc3ae419c42658ef87a3a` (A26 checked EPA configuration, PR #1357).
**Scope:** original Memorithm implementation in Rust, with portable WGSL where GPU kernels are needed. No imported third-party implementation, mandatory external serving engine, or change to the A26/A27 training release criteria.

## 1. Objective

Build a low-overhead native execution layer for SML-GENIUS that makes the Boolean model, its compositional ANF evaluator, its specialist bank and its persistent memory run together efficiently. Separate scientific semantics from scheduling and physical placement. Keep the model independently executable; do not make a serving harness or a research partner a hidden runtime dependency.

The first objective is **exactness under optimized execution**, not a promised speed-up. Reduce end-to-end latency and redundant computation at equal quality, memory budget and inputs. A26 + the checked episodic EPA reader remains the reference; this programme must not delay Astra's separate A27 audit or change its weights.

Internal contracts: [hardware alignment](SML-PASCAL-PVP-HARDWARE-ALIGNMENT-BOOTSTRAP.md) and [A26/A27 activation inventory](CLAUDE-A27-ACTIVATION-INVENTORY.md). Existing experimental results remain scoped to their original evidence.

## 2. Ownership and boundaries

| Area | Authority | Expected output |
|---|---|---|
| SML-GENIUS | Model semantics, ANF/Compose/Witness, routing, native execution entry | Self-contained exact runtime |
| SciRust | Reusable scalar and SIMD bitplane primitives, capability descriptions, independent oracles | Qualified portable operator contract |
| FLAT-ATTENTION | Portable GPU kernels, workgroup geometry, fusion and tuning | Exact WGSL candidates, measured separately |
| NNIS | Optional portable session carrier and device qualification | Cross-backend execution receipts |
| CCOS-Enterprise | Q-Page contents, provenance, versions, persistence and recovery | Consistent memory snapshots; no automatic deletion of learned evidence |
| ElasticXxx | Optional adaptive resource policy | Choose among prequalified plans within explicit budgets |
| RemoteOps | Authorized physical execution and resource admission | Pinned, reproducible host and adapter receipts |

SML owns the runtime's final semantic contract. No vendor SDK is a required dependency for a new native PVP path: retain the existing driver-only hardware sovereignty policy and use WGPU/WGSL for GPU work. Existing CUDA experiments remain distinct controls. Do not fork the model into a Python/Transformer pipeline, substitute a KV cache for its native memory, or expose private checkpoints in a public repository.

## 3. Native execution design

### NIR-A — typed asynchronous execution and admission

Define a Rust execution contract describing the exact model and memory generation, task identity, input identity, dependencies, operator, backend requirements, immutable output reservation and resource envelope. The scheduler decides *when* to execute a declared semantic operation; the backend decides *how*, and neither may alter the answer.

Proposed state machine:

```text
Requested -> Admitted -> Planned -> Submitted -> Completed -> Examined -> Committed
     |            |           |            |             |
     +---------- Refused / Cancelled / Failed -----------+
```

- Single ownership of each reservation; typed transitions and explicit completion receipts. Cancellation must not release an in-flight allocation until completion or a verified drain.
- Separate command preparation, device submission and result reconciliation. Use bounded queues, backpressure, fixed maximum in-flight work, checked integer budget arithmetic and stable operation IDs.
- Schedule independent ready ANF blocks or experts together only when their input generation, supported representation, buffer disjointness and dependencies are compatible. Respect ordered recurrence and memory writes.
- Fairness: admission by declared budgets, oldest eligible work, and bounded batching; measure tail latency, not just aggregate throughput.
- Test deterministic serial reference vs asynchronous plans including duplicated, delayed, cancelled, failed and reordered completions; no lost tasks, stale generations, double commit or capacity overrun.

### NIR-B — capability-based operator selection

Define original Memorithm operator descriptions from native SML semantics: Boolean XOR/AND and bitplane operations, truth evaluation, sparse monomial reduction, composition, routing and memory lookup. A qualified backend advertises the supported operation, layout/width, arity, alignment, shape limits, deterministic behavior, scratch bytes and capability requirements. Keep rejections explicit.

Selection order:

1. Exclude incompatible or unqualified candidates before scheduling.
2. Enforce input identity, precision and peak host/device memory bounds.
3. Choose by previously measured cost on the matching hardware and workload class, with deterministic tie breaking.
4. Record the chosen operator implementation and why it was chosen. A caller requiring GPU fails closed when no compatible GPU backend exists; do not report CPU fallback as GPU success.

Baseline: scalar exact CPU oracle. Candidate families: native u64 and qualified CPU SIMD, portable WGSL u32/vec4 bitplanes, fused stages, sparse fast paths, and safe dense fallback within the selected backend. Include padding, edge widths, empty/all-one gates, sparse and dense inputs, capacity boundaries, overflow and unavailable adapters. Autotune on DEV only; freeze choices before TEST. Keep all existing PVP admission and internalization gates.

### NIR-C — dependency-coherent hierarchical working memory

Separate durable knowledge from evictable derived execution state. CCOS retains authoritative Q-Page identities, provenance, immutable generations and recovery. The runtime may cache derived ANF/expert intermediate states on device, host memory or local storage, but not silently delete trained knowledge, episodic evidence or the last legally needed durable copy.

A cache record is admitted only after exact computation and verification. Identity includes model and organ generation, operation, input/history identity, layout and relevant semantic dependencies. Retain the smallest dependency graph sufficient for deterministic reconstruction. Independent copies do not imply a usable reconstruction path.

Define a reproducible retention policy for eligible *derived* entries:
- estimate reconstruction cost from measured work, not assumed timing;
- determine bytes actually freed after shared dependencies, pinned readers and in-flight reservations are accounted for;
- compare the marginal work avoided per reclaimable byte against a deterministic recency-only control;
- when space is shared, evaluate the joint release plan; a zero-reclaim entry must not be used to fake capacity relief;
- never treat a pending write or allocation as a verified copy; publish only after validation, atomically update the manifest, and re-check restored bytes and versions.

Fault cases: loss of a derived copy, interrupted copy, stale generation, rejected reservation, pinned ancestor, shared dependency, invalid digest, recovery after interruption. Recovery must reconstruct exact state or fail explicitly; no silent degradation of evidence, answers or tenant isolation.

### NIR-D — specialist and memory coordination

Expose a native ready-work view for the expert selector, compositional ANF paths and episodic/procedural/analogical memory readers. Route only among admitted experts using the existing evidence contracts. Separate selection of a logical expert from placement of its physical state; do not activate unqualified specialists from an inventory alone.

For each query, bind the A26 image and verified lesson/memory generations before execution; preserve abstention and evidence provenance. Group evaluations with compatible prerequisites to avoid repeated reads and shared intermediate recomputation. Invalidation on a model, expert or memory generation change must be explicit, not time-based guesswork.

Measure unique experts evaluated, useful logic operations, copy/dispatch counts, cache hits **with valid reconstruction**, actual memory footprint and query-level result correctness. The presence of 25,000 specialist identities is neither proof of 25,000 usable experts nor a throughput claim.

## 4. Ordered implementation and qualification

| Lot | Deliverable | Exit gate |
|---|---|---|
| NIR-00 | Inventory of actual current native entry points and existing PVP/ANF/CCOS contracts; freeze independent fixtures, control and budgets | Explicit ownership, exact source revision and no duplicated implementation |
| NIR-01 | Rust typed execution planner and bounded scheduler, serial reference | Exact paired outputs, deterministic commits, exhaustive small-state and adversarial lifecycle tests |
| NIR-02 | Capability registry and operator dispatch on CPU and portable WGPU | Independent scalar parity for complete outputs, no fallback masquerading as GPU, tested selection/refusal |
| NIR-03 | Coherent derived-state hierarchy and dependency-aware retention | Exact recovery, accounting and version/fault controls; compare cold/warm and pressure traces against recency control |
| NIR-04 | Native destination integration: actual SML-Tutor / Genius inference control vs optimized path | Paired complete model and memory responses; preserve refusal/provenance and all previous gates |
| NIR-05 | Admitted Thor physical comparison via RemoteOps | Repeated same-device measurements, actual GPU marker, matched inputs/resources, no other service interruption |
| NIR-06 | Optional promotion of individually qualified changes | Independent held-out model panel, reproducible evidence, explicit rollback, owner decision |

The first engineering PR after NIR-00 should be one consolidated NIR-01 PR, not ten unrelated experimental branches. Keep other repositories' work in their own reviewed scope. Do not implement dependent lots ahead of their gates.

### Destination test and measurement

The known A26 native control is the checked five-argument `--a26-read IMAGE PIN EPISODIC PIN JOURNAL` path. Its explicit baseline is not the same configuration. Preserve the correct checked reference and existing rollback while adding an experimental opt-in runtime path; a choice of new execution backend is not permission to change semantic behavior. Audit the actual model's input, reader and learner routes before claiming any integration.

Freeze a paired comparison on identical weights, checked lessons, input sets, random seeds where relevant, memory and concurrency limits, host/device, warmup and replay order. Include isolated kernels **and** the actual entry path. Report:

- exact result parity for deterministic operators and full answers, including provenance, refusal and retained competencies;
- first response latency, p50/p95/p99 end-to-end latency, throughput, queue and device time;
- measured host/device peaks, transferred bytes, allocations, reconstructed state cost and cache hits;
- paired gains and losses and denominators across independent FR/EN comprehension, reasoning, mathematics and episodic retention;
- adverse cases at pressure, failure and cancellation; no hidden fallback, no selective reporting.

An optimized path may only become default after reproducible improvement on the declared deployment workload without violating predeclared quality/resource thresholds. If throughput improves but single-query latency or refusal behavior degrades, report the trade-off; no unconditional promotion. A code merge, emulator result or isolated microbenchmark does not establish physical acceleration or A27 improvement.

## 5. Execution boundaries

Original Rust implementation with standard-library ownership and explicit interfaces first; no third-party implementation copied. Use existing repository toolchain, exact-head CI and independent validation. No new dependency or hardware authorization is implied by this roadmap. Preserve immutable A26, its private lessons, and separate A27 training; no modification to existing weight formats or public export of private data. Begin with isolated CPU development. Use only a reviewed, pinned RemoteOps route for any later authorized hardware run, with explicit capacity/time budget and interruption controls.

## Synthèse française

Le but est de créer un moteur d'inférence Memorithm natif et indépendant, sans copier une implémentation externe. Trois priorités : ordonnancement asynchrone en Rust, sélection des noyaux ANF selon les capacités physiques, cache de calcul cohérent par dépendances et générations. Le modèle garde ses propres structures booléennes, CCOS conserve le patrimoine durable, et les experts ne sont activés que sur des preuves qualifiées.

La progression est conditionnelle : inventaire, ordonnancement exact, registre CPU/GPU, mémoire récupérable, raccordement réel à SML-Genius, mesures sur Thor puis décision de promotion. A26 + Claude reste le témoin et Astra poursuit séparément l'audit A27. Aucun gain de performance n'est acquis par cette feuille de route.
