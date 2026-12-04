# V888 delayed-XOR, protocol v4 — declaration (2026-12-04)

Status: **declared before any run**. Nothing in this file may change after the
first Thor run of v4; any change is a v5 with a new hash.

- Protocol id: `sml.v888-delayed-xor/v4`
- Protocol SHA-256 (`protocol_sha256_v4()`, printed by the bin as
  `# protocol_sha256=`): `14e1a3b4eb22e3eff71f366fbf870cebcef206cb022e612e4ea99b8421778ec4`
- v1 (`5ea23395…`), v2 (`6f829a66…`) and v3 (`624a0a77…`) are unchanged (hashes
  pinned in tests). v4 is selected with `--protocol v4`. The TSV gains a last
  column `target` (`xor`, `recall`, or `span` for the v1–v3 span rows).
- Code: `crates/sml-core/src/v888_delayed_xor_esn.rs` (new module).

## Why a v4

v1, v2 and v3 agree (`docs/V888_DELAYED_XOR_V{1..3}_RESULT_*.md`): with
unit-weight, delay-1 Boolean, integer and spiking rails, the reference graph
has no delayed-XOR advantage over its matched controls, and the limit is the
dynamics' code. Parity mixing spreads each input over high-order combinations
of many nodes, so a bounded readout cannot read it, whatever the readout fit or
the comparison. v3's capacity was a step at 64 readout nodes, flat in delay.

v4 therefore changes **the dynamics only**: it uses the classical
reservoir-computing regime used to compare connectome reservoirs with null
models, a continuous-state echo-state network on the same directed graph.

## Dynamics

`x_i(t+1) = tanh(g · Σ_{p ∈ pred(i)} x_p(t) + u_i(t))`, with `u_A = a(t)`,
`u_B = b(t)` in {−1, +1} (input scale 1) and `u = 0` elsewhere. Unit weight on
every edge, delay 1, state reset to 0 before every trial.

Gain `g = ρ / ρ(W)`. `ρ(W)` is the Perron root of the unit adjacency: exactly 0
for an acyclic graph (then `g = ρ`), otherwise estimated by 500 lazy power
iterations on `W + I` from the all-ones vector with max-norm normalisation.
Three rails, one per target radius ρ ∈ {0.5, 0.9, 1.1}: `esn_r05`, `esn_r09`,
`esn_r11`. Each arm is scaled by its own `ρ(W)`, printed in the output.

## Readouts and targets

Readout nodes: the v3 port-distance order (R, A, B, then by min directed hop
distance from A or B), budgets K ∈ {4, 8, 16, 32, 64} as prefixes. Features
are the real states at the last tick.

- `ridge_linear`: ridge on `[1, x]`, λ = 1e-3, labels ±1, sign decision.
  This is the classical reservoir readout.
- `kernel_quadratic`: the v3 kernel `(1 + <x, y>/K)^2`, λ = 0.1, on real states.

Targets: **delayed XOR** `a[t−d] XOR b[t]` (primary), and **delayed recall**
`a[t−d]` (secondary, describes memory). Delays d ∈ {1, 2, 4, 8, 12, 16, 24},
32-tick trials, label at the last tick. 1024 training trials (seeds
500001..=501024) and 1024 test trials (600001..=601024), fresh seeds.

Controls: shift register over the delays and no reservoir, both in ±1, read by
the same two readouts; the four matched arms.

## Analysis plan (fixed now, same rules as v3)

Per case × arm × rail × readout × target: capacity C = mean held-out accuracy
over the 35 cells (7 delays × 5 budgets).

1. Controls per readout × target × delay.
2. Capacity curves per rail × readout × arm (by budget, by delay), for XOR and
   for recall.
3. **Primary paired comparison (XOR)**: for each of the 6 rail × readout pairs
   and each matched control c, wins = cases with C_ref − C_c > 0.01, losses =
   cases with C_c − C_ref > 0.01.
4. Secondary paired comparison (recall), same counts, descriptive only.

Reading rules:

- A pair is **informative** only if for at least one arm C ≥ 0.55 on ≥ 6/12
  cases and C ≤ 0.97 on ≥ 6/12 cases.
- "Reference ahead of c" = wins ≥ 10/12; "c ahead of reference" = losses ≥ 10/12.
- **Candidate topology signal** (primary only): an informative XOR pair with
  the reference ahead of all four controls. Even then, **no topology claim**:
  a candidate goes to a separately declared confirmatory v5 on fresh seeds.
- A recall-only difference is reported, not interpreted as a delayed-XOR signal.
- A null is retained and reported as is.

`topology_advantage_claim=false biological_claim=false promotion=false`.

## Run

scirust workflow `v888-delayed-xor-sml-thor.yml` with `protocol=v4` and
`sml_ref` pinned to the commit that introduced this file. Results go to
`docs/V888_DELAYED_XOR_V4_RESULT_<date>.md`.
