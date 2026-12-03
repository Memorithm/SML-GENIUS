# SML-BCD/11 — packed native recurrent interventions

Offline single-input LocalAnfNetwork backend. Lane zero in each u64 word
holds the unmodified reference; lanes 1 through 63 hold single-coordinate
initial perturbations in caller order. Identical future input is broadcast
to all lanes. Use the existing synchronous step_lanes and native readout
evaluation, then XOR each state/readout lane with the reference.
Unused lanes are ignored. Batch boundaries cannot alter logical effects.

Return exactly the BCD-3 scalar report plus physical word-level gate call
count and batch count. Shared validation preserves the same limits and
logical budget, including report memory bound. For S sources, H cycles
and W state bits, scalar gate evaluations are (S+1)*H*(W+1).
Packed word gate invocations are ceil(S/63)*H*(W+1).
The count ratio is not a wall-clock speedup: scratch products, reference
replication, lane packing, extraction and sparse output allocation have
different costs. Logical gate evaluations are kept unchanged in the
compatible report. No inference-time changes.

Test exact equality with scalar report on nonlinear recurrent rings
and single-bit parity at widths 1, 2, 63, 64, 65, 126, 127, 128 and 256,
with reversed source ordering and mixed shared inputs. Test identical
invalid source and budget errors. No extra dependency.

Reproduce: cargo test --locked -p sml-core --lib boolean_causal_packed

Next: physical qualification with fixed scalar/packed pairs, repeated
timings, workload dimensions, output digest and peak RSS. Use RemoteOps
admission and do not interrupt higher-priority SML-TUTOR campaigns.
