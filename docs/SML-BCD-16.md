# SML-BCD/16 — sparse packed causal propagation

Compute one scalar baseline of all synchronous states and outputs.
For each batch of at most 64 interventions, represent differences from
the baseline at each coordinate as a u64 word. Each lane represents a
distinct initial-coordinate flip. The separate baseline frees lane zero;
all 64 lanes can represent interventions.

Reverse essential ANF adjacency is identical to BCD-15. Only targets
of nonzero difference words need evaluation. Deduplicate and sort those
targets; gather a frozen previous-state word vector by XOR of baseline
broadcast bits and differences. Evaluate affected native gates with
evaluate_lanes. XOR the results with the next baseline, mask inactive
lanes, and extract only set difference bits into each logical report.
Readout uses the next-state words and the shared input. Skip it unless
a functional state input has a nonzero difference word.

Correctness follows from lane independence and exact local functional
support. A skipped gate equals the scalar baseline in every lane.
If all difference words vanish, fill remaining empty effects without
gate calls. Individual extinct lanes cannot reappear. Preserve sorted
state coordinates and original source order. No approximation.

The logical admission limit and compatible report are unchanged.
Separate scalar baseline calls, packed state/readout calls, reverse
edge visits, gathered words, changed lane-coordinate entries, batch
count and extinct batch steps. Gate calls are not CPU instructions or
elapsed time. Full word gathering, topology construction, sorting,
allocations and report assembly may dominate on sparse workloads.

Qualification fixtures compare complete reports with scalar, dense
packed and scalar sparse engines, including widths 1, 8, 63, 64, 65,
128 and 256, three wiring families, mixed inputs, XOR cancellation,
and budget refusal. These are assertions pending execution.

Reproduce: cargo test --locked -p sml-core --lib boolean_causal_sparse_packed

Next: run a four-backend paired physical benchmark with explicit sparse
and dense families, different fan-in and horizons, matched full report
semantics, and no timing-based tuning on held-out families. Reuse
measured thresholds in the synchronous Boolean architecture only after
qualification. No production dispatch change or priority host workload
interruption.
