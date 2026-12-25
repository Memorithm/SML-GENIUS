# NIR-02: capability registry and operator choice

Status: experimental, called by no command. Code: `sml_runtime::native_exec`, files `registry.rs`, `program.rs`, `anf.rs` and `wgpu.rs`. Base: `6132be8`. Previous lot: [NIR-01](SML-NIR-01-EXECUTION-SCHEDULER.md). **No speed-up is measured or claimed.** No kernel was added. Weights, checkpoint formats and the A26 and A27 commands are unchanged.

## Contract

The caller names a target. The registry excludes the candidates that do not qualify, applies the hard bounds, then compares costs.

| Guarantee | Mechanism |
|---|---|
| No declared-only qualification | The registry runs a panel twice on each candidate and compares every output byte with the scalar control |
| No CPU result reported as GPU | `Target::Gpu` accepts only an adapter that its driver reports as integrated or discrete. A software adapter needs the separate target `GpuInterface`, reserved for correctness tests |
| No fallback after a failure | A device error is a failed operation. `executed()` names the implementation and the device only when they produced the output |
| Explicit refusal | `NoImplementation` lists one reason per candidate. The plan is unchanged |
| Bounded memory | Host bytes become the scratch reservation of the scheduler. Device bytes have a separate bound. One execution at a time uses the device |
| Deterministic choice | Lowest frozen cost for the same implementation revision, device and workload class. Ties and missing costs follow registration order |
| Traceable choice | A `Selection` holds the implementation, device, panel digest, resources, reason, cost table digest and rejected candidates |

Without a cost table, the first eligible candidate runs: the scalar control on the CPU, the unconditional kernel on WGPU. **The repository contains no cost table.** Measured costs belong to NIR-05. They must be tuned on DEV data and frozen before TEST.

## Registered implementations

| Operator | CPU | WGPU | Owner of the code |
|---|---|---|---|
| `anf-program`: factored Boolean program, 64 lanes per block | Scalar control, `u64` in three pruning modes | `u32` pairs in the same three modes | `NativeAnfProgram`, `portable_anf` |
| `pvp6-anf-bank`: ANF gate bank | Monomial scan (control), submask, Pascal, three bit-sliced arms | None, so a GPU target is refused | `Pvp6Bank` |

The three pruning modes cover the sparse fast path and the dense form within one backend. WGPU code is compiled only with the `portable-gpu` feature of `sml-runtime`.

## Contracts read in the other repositories

| Repository and revision | What it defines | Use in this lot |
|---|---|---|
| SciRust `dca8556` | `PvpBackendV1` (scalar, AVX2, AVX-512, NEON, SVE) with a check of availability before any change of state. `Capability` keeps "compiled" and "available" apart | Same separation here. Its SIMD transform is not imported in this lot |
| NNIS `1c1e5b5` | `u64` and `u32` layouts of a PVP bank, with canonical zero padding. Software adapters are correctness evidence only | Same rule for software adapters |
| FLAT-ATTENTION `17a1754` | Its PVP modules and shaders have moved to `flat-lab` (`docs/RESEARCH_SPLIT.md`) | None. `flat-lab` was not read |

No code was copied and no dependency was added. An AVX2, NEON or address-major WGSL candidate can later be registered in the same way, after internalization under the existing PVP admission rules.

## Qualification

- 24 frozen cases of four programs, the last one composed over the first three: 1 to 130 blocks, up to 256 inputs, empty and all-one inputs, sparse and dense gates. Digest `b890b1c7…b0b7`. The oracle in the tests shares no evaluator with the library.
- All seven implementations of `anf-program`, serial and scheduled on four workers, equal the oracle on complete outputs.
- All six arms of the bank equal the NIR-00 monomial oracle, direct and composed, from 1 to 129 addresses.
- Refusals: missing, wrong, unstable, disguised, software and failing devices, exact byte bounds, invalid shapes.
- Nineteen deliberate defects, introduced one at a time in a scratch copy, for example a CPU retry after a device error or a software adapter reported as physical. The first run missed two. One was that adapter case, so a test was added. The other did not change behavior and was replaced. All nineteen are now detected. This was a one-off check, not a CI job.

The WGPU tests ran on llvmpipe, a software adapter. They establish correctness of the WGSL path, not the behavior of a physical GPU. In CI, the job `Native A2 portable GPU` requires the adapter, so these tests cannot be skipped silently there.

```bash
cargo test --locked -p sml-runtime --test native_exec_program --test native_exec_anf
SML_PORTABLE_GPU_REQUIRED=1 cargo test --locked -p sml-runtime --features portable-gpu --test native_exec_wgpu
```

## Limits

- Qualification covers a panel, not every program. The kernel also checks its own receipts.
- Byte counts are logical payloads. They exclude allocator, driver and shader compiler memory.
- The WGPU path compiles its pipeline for each operation. It is exact, not tuned.
- One scheduler serves one class, so a plan cannot mix CPU and GPU operations.
- The identity of an operation covers its semantics and reservation, not the name of the chosen implementation. That name is in the `Selection`.
- Routing and memory lookup are not registered yet. They depend on the readers studied in NIR-04.

## Rollback and next step

No command calls this code. Removing the additions to these four files, the feature and the CI step restores NIR-01. `Pvp6Bank` blocks added with `push` keep their previous path and identity.

The connection to SML-GENIUS stays open. [Issue 1365](https://github.com/Memorithm/SML-GENIUS/issues/1365) tracks it, with its owner, its destination command and what blocks it. NIR-03 (recoverable derived state) can start once this lot is accepted and needs CCOS-Enterprise.

## Synthèse française

NIR-02 ajoute un registre qui choisit une implémentation qualifiée ou refuse en donnant la raison. Chaque candidate est comparée au calcul scalaire sur des sorties complètes. Une demande GPU n'est jamais servie par le CPU ni par un adaptateur logiciel. Les tests WGPU ont tourné sur un adaptateur logiciel : ils prouvent l'exactitude, pas la vitesse ni le comportement d'un GPU physique.
