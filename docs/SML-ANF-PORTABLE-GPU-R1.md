# SML ANF portable GPU R1 — execution and evidence contract

Base `fe1fb0a6eb456cc94e35e96a858506f5f5c1539a`, native convergence #1346.

The SML model retains its own ANF semantics. This lot lowers the accepted
`NativeAnfProgram` to immutable bounded portable commands; there is no second
learner, no new checkpoint, no default-path change and no global expansion of
a factored circuit. Local dense gates enumerate only the existing bounded
coefficient table; sparse gates reuse the native preorder, terminals and
adaptive probes. An instruction record is eight little-endian `u32` words.
The GPU stores each packed 64-lane block as two adjacent `u32` halves and
one invocation owns one independent block of scratch. The reference baseline
is intentionally simple, not a claim of optimal device scheduling.

- Core entrypoint: `NativeAnfProgram::prepare_gpu_plan` with record, logical
  plan, compiler temporary and scratch caps. The resulting fields are private;
  it cannot accept caller-invented records. Preparation refuses overflow and
  forward addresses. It reuses `WideAnfGate`'s exact pruning plan.
- Optional destination: `sml-native-kernels` feature `portable-anf`,
  `PortableGpu::prepare_anf` then `PreparedPortableAnf::execute`. WGPU/WGSL,
  no CUDA/driver shim, and no new provider or external model dependency.
  The device code and buffers are held resident for repeated dispatches.
  Each dispatch uploads block-major data, updates parameters, then reads
  actual output and work counters. Logical buffer limits include readback;
  host/driver allocations and physical RSS/VRAM are distinct. Physical mode
  refuses CPU, virtual or unknown adapter kinds; no simulation fallback.
- The kernel visits or skips sparse prefix subtrees exactly. Under adaptive
  policy, the identical sampled depth-three probes and threshold as native
  CPU determine the policy per block. Dense local slots are unconditional.
  Both u32 halves must be zero to skip an entire 64-lane subtree (explicit
  isolated bits 31/32/63). Every input word describes 64 valid lanes; a caller
  with a partial final word must pad and mask the unused output lanes outside
  this low-level executor. Dispatch guards handle partial workgroups. The receipt
  verifies truth/wide counts, prefix visits plus skips, and expected sampling.

## Verification

`cargo test --locked -p sml-core anf_native_program::gpu_plan --lib`
uses an independent u32-pair command interpreter strictly as a CPU oracle
against the native u64 path. It tests all 16 binary truth tables, dense/local
and wide/factored operation composition, matched marginal densities, exact
pruning counters and budget refusal. This interpreter is never a fallback.

`cargo test --locked -p sml-native-kernels --features portable-anf portable_gpu::anf::tests`
validates WGSL through Naga without opening a device and checks the logical
allocation guard. The optional WGPU test compares actual device outputs and
counters with native CPU on the same independent blocks, including grouping
versus interleaving and inverse permutation. Set
`SML_PORTABLE_GPU_REQUIRED=1 SML_PORTABLE_GPU_REQUIRE_HARDWARE=1` for the
physical gate; absent a suitable adapter, the ordinary test must explicitly
report skipped, not claim GPU parity. The existing hosted A2 lavapipe
workflow enables `portable-anf` and requires an adapter for correctness.
The separate physical trusted-main workflow is unchanged and no dispatch
is triggered by this lot.

## Physical experiment (not authorized by this source change)

Use RemoteOps with an exact accepted commit, reviewed controller, actual
free physical device and lease, fixed memory/time budgets, no service restart
or fallback. Distinguish cold preparation, resident steady-state execution,
packing, reorder/copy/synchronization and inverse restoration. Compare
unconditional, forced and adaptive with dense, sparse, mixed and identical
marginal-density cohorts; preserve original order for the oracle. Report
p50/p95, throughput, actual adapter and logical/physical memory separately.
The bounded `native_anf_gpu_bench` example requires a physical adapter and reports cold preparation plus matched CPU/device p50/p95, first dispatch, actual skip counts, packed outputs and logical device bytes. It refuses software/virtual devices. No claim of model quality or throughput improvement until measured. After the primitive is qualified, the next integration must pass actual persisted Tutor checkpoints through the same plan and an explicit opt-in GPU re-examination entry; R1 does not make the default Tutor or model execution path GPU-backed.
