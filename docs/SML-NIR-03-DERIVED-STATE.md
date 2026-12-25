# NIR-03: recoverable derived states and dependency-aware retention

Status: experimental, called by no command. Code: `sml_runtime::native_exec::derived`. Base: `e04ba8b`. Previous lot: [NIR-02](SML-NIR-02-OPERATOR-REGISTRY.md). **No speed-up is measured or claimed.** Weights, checkpoint formats, the A26 and A27 commands and CCOS are unchanged.

## What it keeps, and what it never touches

The cache keeps outputs of pure plan operations, such as the words of an ANF block. Each one can be computed again from inputs that others own. It has no function that writes or deletes a weight, a lesson, an episode or a Q-Page. CCOS remains the only owner of durable knowledge, its retention and its recovery. A CCOS snapshot appears here only as the memory digest of a generation.

## Contract

| Guarantee | Mechanism |
|---|---|
| An entry is what it says | Its identity covers tenant, model and memory generation, operator and revision, input, ordered dependencies and output size |
| Only verified bytes are published | Receipt digest and declared size are checked. A second result that differs from the first is an error, not a replacement |
| Exact recovery or explicit failure | A missing state comes from a verified copy or from a rebuild, checked against the first digest. If neither works, the caller gets the error |
| Shortest rebuild path | A rebuild stops at the first available copies. Recipes that a copy needs are never collected |
| Explicit invalidation | `activate` ends the previous generation of a tenant at once, on disk too. Late results are refused, even if that generation returns |
| Tenant isolation | No entry, payload or file is shared across tenants, also when the bytes are equal |
| Bounded memory | Payloads, reservations and payloads held only by readers count. A request that cannot fit is refused and nothing is released |
| Bounded metadata and storage | Limits on entries and stored bytes. A full storage refuses new copies |

`DerivedCache::fetch` gives one state and rebuilds only what is missing. `CachedBackend` puts the cache under the NIR-01 scheduler, which still visits every operation and copies its result.

## Retention

Candidates are payloads whose bytes really come back. A payload with a reader, an empty payload and a reservation are not candidates. Payloads shared by several recipes count once.

- **Control, `Recency`:** least recently used first.
- **`WorkPerByte`:** least expected rebuild work for each released byte first. The work covers every recipe that the release makes more expensive, weighted by its past uses. Unused entries age through a rising floor.

Choices are made jointly: each one takes the previous ones into account, and superfluous ones are given up. Decisions use integers only, never a clock. Work is the count that the backend reports for what it has executed, for example monomial evaluations for `AnfBackend`.

## Local storage

A released payload is written to a private directory if reading it costs less than a rebuild, by a declared cost for each KiB. The payload is written to a temporary file, synchronized, renamed, then read back and checked. Only then is a new manifest published in the same way. After a restart, a copy is used once its recipe has been declared again and its bytes have been checked. A damaged manifest is discarded and the cache starts empty.

## Results against the recency control

The 240 states of the frozen NIR-00 bank corpus, 1,200 requests, each trace played twice. All answers equal the independent oracle. The numbers are thousands of monomial evaluations (**less is better**), not times. The test `both_policies_are_exact_and_their_work_is_frozen` checks the exact values.

| Trace | Memory | Recency, cold | Work per byte, cold | Recency, warm | Work per byte, warm |
|---|---:|---:|---:|---:|---:|
| Uniform | 16 KiB | 10,543 | 10,079 | 10,543 | 10,065 |
| | 48 KiB | 8,249 | 6,879 | 8,183 | 6,590 |
| | 96 KiB | 4,998 | 3,194 | 4,683 | 2,250 |
| Skewed | 16 KiB | 7,641 | 5,399 | 7,608 | 5,229 |
| | 48 KiB | 3,080 | 2,290 | 2,954 | 1,998 |
| | 96 KiB | 1,534 | 1,196 | 1,285 | 679 |
| Final results in a loop | 16 KiB | 42,691 | **43,584** | 42,660 | **43,869** |
| | 48 KiB | 41,088 | 19,309 | 41,025 | 11,825 |
| | 96 KiB | 41,088 | 932 | 41,025 | 0 |
| Moving popularity | 16 KiB | 5,742 | 4,192 | 5,742 | 3,641 |
| | 48 KiB | 884 | **1,589** | 883 | **1,228** |
| | 96 KiB | 884 | **1,072** | 881 | 759 |

Bold marks the losses of `WorkPerByte`. It keeps formerly popular states too long when popularity moves, and does slightly worse on a loop far larger than the memory. With 256 KiB everything fits, so both do the same work (831 or 884 cold) and none when warm. These traces are synthetic. They do not say which policy suits real requests, so neither is a default.

## Qualification

- Every trace of five steps over a graph with a shared payload and a diamond, for three bounds and both policies: exact bytes, independent accounting.
- Loss of a release compared with a full recomputation, for every subset of absent payloads.
- Storage stopped at each of its changes, with and without the last change on disk, across a change of generation, then restarted: exact states, no damaged copy, no orphan.
- Damaged, truncated, missing and swapped-by-link files, a write that lies, a full storage, a second owner.
- Failed, panicking and non-reproducible operations, late results, refused reservations, pinned dependencies, two tenants.
- The NIR-01 scheduler with four workers through the cache, at three memory bounds, equals the oracle.
- 37 deliberate defects, introduced one at a time in a scratch copy. Four were missed at first: joint choice, weighting by bytes, tenant in file names and removal of a damaged dependency. Tests were added. All 37 are now detected. This was a one-off check, not a CI job.
- The review of the pull request found three more: a dependency of another tenant accepted when declared in the same call, inputs held too long after a rebuild was skipped, and a reservation kept after a panic. Each has a fix and a test that fails without it.

```bash
cargo test --locked -p sml-runtime --lib derived
cargo test --locked -p sml-runtime --test native_exec_anf
```

## Limits

- **No device tier.** States are kept in host memory and local storage only. Nothing was run on a GPU.
- The storage tests stop between changes and damage files. They do not cut the power of a real disk.
- A digest detects damage, not a malicious process that can write to the private directory and rewrite the manifest.
- Copies stay in storage until their generation ends or they are found damaged. There is no eviction from storage.
- Before a release, the policy assumes that no new stored copy will be made, so it overestimates the loss of states that will be stored. It also counts two recipes with equal bytes as two rebuilds.
- The choice examines every candidate. Its own cost is not measured and grows quickly with the number of entries.
- Byte counts are logical payloads, without metadata or allocator overhead. Checking a new storage copy briefly needs a second buffer.
- One cache needs one unit of work. Only `AnfBackend` reports it today.
- Storage writes happen while the cache is locked, so other workers wait.

## Rollback and next step

No command calls this code. Removing the `derived` directory, its export and the `Metered` implementation of `AnfBackend` restores NIR-02. The storage directory holds only derived states and can be deleted.

The connection to SML-GENIUS stays open. [Issue 1365](https://github.com/Memorithm/SML-GENIUS/issues/1365) tracks it, with its owner, its destination command and what blocks it. NIR-04 connects the lots to the real reading path. It needs the private A26 and episodic images, and real request traces to compare the two policies.

## Synthèse française

NIR-03 ajoute un cache d'états dérivés : des résultats intermédiaires que l'on sait toujours recalculer. Les connaissances durables restent à CCOS et ce code ne peut pas les effacer. Un état perdu est relu et vérifié, ou recalculé à l'identique, sinon l'erreur est signalée. Un changement de modèle ou de mémoire invalide tout de suite les anciens états. La politique fondée sur le travail évité fait moins de calculs que le témoin par récence dans la plupart des essais synthétiques, mais elle perd quand les demandes populaires changent vite. Aucun gain de vitesse n'est mesuré, et rien n'est conservé sur GPU.
