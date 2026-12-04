# V888 delayed-XOR campaign — first Thor run (2026-12-03)

Status: first execution of `sml.v888-delayed-xor/v1`. Descriptive, held-out counts only. No topology-advantage, biological or promotion claim.

## Identity

- Thor run: `Memorithm/scirust` Actions run 47226216067 (workflow `v888-delayed-xor-sml-thor.yml`, PR scirust#1745), runner `scirust-arm64`, aarch64, Rust 1.89.0.
- SML harness commit: `71ed8eaad075f7b0778e9b86bd920451e46764fd` (21 `v888_` unit tests passed on Thor before the run).
- Inputs: the 12 BOOL-0.2a source cases x 5 arms from run 35726122553, read from the hash-verified same-host cache and re-verified after the run (PORTS-DYN1 receipts).
- Per-case result SHA-256 (`results.sha256`):

```
db4b3d34f1fc8fb7da96962de3611ebaebb963a4b5c17c2557ad10b95eaa91ec  ranked-n2048-s17.tsv
12e81a1ff2a7fb28cf8c95508daab5d3b30097e078b5620618b433610c7bcf20  ranked-n2048-s29.tsv
79a030c17d744ccfd5bd2b8a4cce9cf2e6407e8c778b8d6ea6b83106a8b6519b  ranked-n2048-s43.tsv
289fe5c9eb01cc9b8df40b18c9f575f8b298f4152d97dcdf294a0a5121db26ad  weak_bfs-n128-s17.tsv
b05bc1fbf8543cc1c6d9147e1f7cfbd1db2d9ad5b19453699b409c9098ea279d  weak_bfs-n128-s29.tsv
fed1a9d8f4032748b19b6c4352567e8b143f777799b76d46055a7f5ee930ad14  weak_bfs-n128-s43.tsv
30bacd50258a194ee2b668bd416782d1491533d78b77e30c730836e846036a55  weak_bfs-n2048-s17.tsv
444499a23092a2c831d109830105f2fa4c5a81617060fae27d1234fedd5d4df4  weak_bfs-n2048-s29.tsv
35dafec6bb0690195bdf6bd3c9b245402b45ec6dd783bd95131dc89d915432d5  weak_bfs-n2048-s43.tsv
9be5d9066dbdf827b877c205f98f87f045cf5ec8f95d0e24db8736d17aa4c24f  weak_bfs-n512-s17.tsv
ca609c47255829c624f8fcd1458660b536053707336e2d5572b4a7ee98a12e1d  weak_bfs-n512-s29.tsv
626f45c413a9efb64efa15f1cbf07505dd597b8190d1a9ee5199b761816bb236  weak_bfs-n512-s43.tsv
```

## Result

All arms, rails and readouts are at chance. The required sanity controls behave as designed:

- the exact shift register reaches 1.0000 with the GF(2) readout at every delay (labels, washout and readout fitting are correct). The ridge readout stays near 0.5 on it, as expected for a linear readout on XOR;
- the no-reservoir control is at chance (0.495–0.512).

Reference graphs never leave the chance band: mean held-out accuracy per (rail, readout, delay) lies in 0.470–0.518, and the best single case reaches 0.543. "Best matched control" is a maximum over four arms, so it is biased upward and is not a fair comparator; reference > best control in 0–5 of 12 cases.

Reservoir rails (12 cases): mean reference, mean best matched control, cases with reference > best control
| rail | readout | delay | ref | best ctrl | ref>ctrl | ref max |
|---|---|---:|---:|---:|---:|---:|
| boolean_affine | gf2_affine | 1 | 0.5017 | 0.5104 | 2/12 | 0.5177 |
| boolean_affine | gf2_affine | 2 | 0.5012 | 0.5084 | 5/12 | 0.5276 |
| boolean_affine | gf2_affine | 3 | 0.5014 | 0.5113 | 2/12 | 0.5219 |
| boolean_affine | gf2_affine | 4 | 0.5004 | 0.5093 | 3/12 | 0.5146 |
| boolean_affine | gf2_affine | 6 | 0.5050 | 0.5125 | 2/12 | 0.5182 |
| boolean_affine | gf2_affine | 8 | 0.5017 | 0.5118 | 2/12 | 0.5229 |
| boolean_affine | ridge_threshold | 1 | 0.5025 | 0.5104 | 4/12 | 0.5214 |
| boolean_affine | ridge_threshold | 2 | 0.4985 | 0.5099 | 2/12 | 0.5177 |
| boolean_affine | ridge_threshold | 3 | 0.5029 | 0.5153 | 0/12 | 0.5120 |
| boolean_affine | ridge_threshold | 4 | 0.4996 | 0.5108 | 4/12 | 0.5141 |
| boolean_affine | ridge_threshold | 6 | 0.5037 | 0.5145 | 1/12 | 0.5182 |
| boolean_affine | ridge_threshold | 8 | 0.5016 | 0.5101 | 1/12 | 0.5135 |
| boolean_parity_and | gf2_affine | 1 | 0.4971 | 0.5105 | 3/12 | 0.5177 |
| boolean_parity_and | gf2_affine | 2 | 0.4965 | 0.5129 | 0/12 | 0.5130 |
| boolean_parity_and | gf2_affine | 3 | 0.4984 | 0.5099 | 3/12 | 0.5234 |
| boolean_parity_and | gf2_affine | 4 | 0.4957 | 0.5107 | 1/12 | 0.5120 |
| boolean_parity_and | gf2_affine | 6 | 0.5076 | 0.5138 | 3/12 | 0.5286 |
| boolean_parity_and | gf2_affine | 8 | 0.5010 | 0.5120 | 2/12 | 0.5156 |
| boolean_parity_and | ridge_threshold | 1 | 0.4966 | 0.5112 | 1/12 | 0.5198 |
| boolean_parity_and | ridge_threshold | 2 | 0.4987 | 0.5137 | 1/12 | 0.5156 |
| boolean_parity_and | ridge_threshold | 3 | 0.5066 | 0.5150 | 3/12 | 0.5427 |
| boolean_parity_and | ridge_threshold | 4 | 0.5016 | 0.5149 | 4/12 | 0.5182 |
| boolean_parity_and | ridge_threshold | 6 | 0.5022 | 0.5118 | 2/12 | 0.5182 |
| boolean_parity_and | ridge_threshold | 8 | 0.5006 | 0.5125 | 2/12 | 0.5260 |
| integer_event | gf2_affine | 1 | 0.4703 | 0.4830 | 0/12 | 0.4703 |
| integer_event | gf2_affine | 2 | 0.4990 | 0.5003 | 0/12 | 0.5000 |
| integer_event | gf2_affine | 3 | 0.4919 | 0.4971 | 0/12 | 0.5115 |
| integer_event | gf2_affine | 4 | 0.4948 | 0.4972 | 0/12 | 0.4964 |
| integer_event | gf2_affine | 6 | 0.5155 | 0.5185 | 0/12 | 0.5182 |
| integer_event | gf2_affine | 8 | 0.4984 | 0.4991 | 0/12 | 0.4984 |
| integer_event | ridge_threshold | 1 | 0.4751 | 0.4802 | 0/12 | 0.5036 |
| integer_event | ridge_threshold | 2 | 0.5000 | 0.5001 | 0/12 | 0.5000 |
| integer_event | ridge_threshold | 3 | 0.5073 | 0.5105 | 0/12 | 0.5104 |
| integer_event | ridge_threshold | 4 | 0.4948 | 0.4986 | 0/12 | 0.4964 |
| integer_event | ridge_threshold | 6 | 0.5182 | 0.5185 | 0/12 | 0.5182 |
| integer_event | ridge_threshold | 8 | 0.5034 | 0.5038 | 0/12 | 0.5234 |
| lif | gf2_affine | 1 | 0.4703 | 0.4753 | 0/12 | 0.4703 |
| lif | gf2_affine | 2 | 0.5012 | 0.5041 | 1/12 | 0.5104 |
| lif | gf2_affine | 3 | 0.4960 | 0.5016 | 1/12 | 0.5177 |
| lif | gf2_affine | 4 | 0.4991 | 0.5051 | 0/12 | 0.5255 |
| lif | gf2_affine | 6 | 0.5138 | 0.5186 | 1/12 | 0.5224 |
| lif | gf2_affine | 8 | 0.4984 | 0.5036 | 0/12 | 0.4984 |
| lif | ridge_threshold | 1 | 0.4790 | 0.4842 | 1/12 | 0.4974 |
| lif | ridge_threshold | 2 | 0.4997 | 0.5007 | 0/12 | 0.5000 |
| lif | ridge_threshold | 3 | 0.5016 | 0.5133 | 0/12 | 0.5104 |
| lif | ridge_threshold | 4 | 0.5050 | 0.5085 | 2/12 | 0.5339 |
| lif | ridge_threshold | 6 | 0.5182 | 0.5185 | 0/12 | 0.5182 |
| lif | ridge_threshold | 8 | 0.5016 | 0.5030 | 0/12 | 0.5016 |
topology_advantage_claim=false biological_claim=false promotion=false

## Reading

This is a null result at this protocol, retained as evidence. With unit weights, delay one, a 64-node readout and the original BOOL-0.2a ports, none of the four declared dynamics carries `a[t-d] XOR b[t]` into the readout state, on the V888 reference graphs or on their matched controls. It says nothing for or against V888 topology.

Likely contributors, not yet separated: (1) the readout sees 64 of 128–2048 nodes, seed-ranked rather than chosen by reachability from A/B; (2) the affine Boolean rail mixes inputs through dense recurrence so that the target is not in the span of 64 bits; (3) the numeric rails with all-positive unit weights tend to saturate or stay silent (identical reference/control accuracy at several delays). Four of twelve references have no directed path from an input to the readout port (PORTS-DYN1).

Next diagnostic, before any protocol change: an exact GF(2) span test for the affine rail (is `a[t-d]` in the span of the readout bits at all?), which separates readout capacity from graph mixing. Any change of readout selection, weights or rails is a new, separately pre-declared protocol version.

## Addendum (2026-12-04): exact GF(2) span test

Thor run 47375891665 (`workflow_dispatch` of `v888-delayed-xor-sml-thor.yml` on scirust `master`, SML harness `5ea2fabb43bda59cb673df552bb4f73049c53b69`, same 12 cases x 5 arms, inputs re-verified). `affine_span` propagates the exact GF(2) form of every node over the 256-tick input history from the zero state and tests membership in the span of the 64 readout nodes at the last tick.

Result, every case and every arm (reference and all four matched controls), every delay:

| tested form | in readout span |
| --- | ---: |
| `a[t-d] XOR b[t]` (target) | 0 / 60 |
| `a[t-d]` alone | 0 / 60 |
| `b[t]` alone | 0 / 60 |

So the first-run null for the affine rail is not a readout-fitting problem: with unit weights and delay one, the readout bits are mixtures of long input histories and the target is not exactly representable by any GF(2) readout over these 64 nodes, on V888 references and controls alike. Not even the current input `b[t]` is isolated. The synthetic chain fixture, where the target is in span, confirms the test itself (`affine_span_matches_the_chain_and_the_reversed_chain`).

Consequence for the protocol: on these graphs, the delayed-XOR question is decided by the readout/port design and by the dynamics, not by topology. A next protocol version would have to change one of those (for example readout nodes chosen by distance from the input ports, an exactly representable target window, or non-unit dynamics), declared before running. Result hashes:

```
cfa0c9cb7fab8984c427887147cd392c7ddad14a63f778def5f864e8fb39a0b8  ranked-n2048-s17.tsv
bc10243db243b4f4bfc2e0ce5d73d90a34d6e05ce259cd9360078cc63cb0335b  ranked-n2048-s29.tsv
54f342cd94cf64360ddb719e5b83a504d83e5a294828822d115c06d8fbb7dbae  ranked-n2048-s43.tsv
43c8c10744277f891af4ed7d45cac94d5fd6dec8f47fa1e19d7f28a27eb7af8f  weak_bfs-n128-s17.tsv
5f08483b28b38808732f83c61fefa2eccaf54982c7cce3e1040be536f43176b2  weak_bfs-n128-s29.tsv
5ee74a6aeb827cfec806fce52d40fac4bae37fb3beb2c8dc708985e09269e9c7  weak_bfs-n128-s43.tsv
b0ab53031af64ba1b74225abcd9a82a54ef75aff692efea540cdaaf60a15c664  weak_bfs-n2048-s17.tsv
db7e2436e3c92ed4f11f76ca6a91574d3b37c679619ee228daaea05df917e60c  weak_bfs-n2048-s29.tsv
affcf7cbbc5e341e88355566b6ef2e75e966b77b09e0141391983f50492a2c88  weak_bfs-n2048-s43.tsv
2ee0e037cc734dba737032f27a8c045047e0108728cf611e106c6fd06416903f  weak_bfs-n512-s17.tsv
89a19c32ef85c0af09a6aedc451b4fb7a9f64ed5953395a2591f6a65ffa568bf  weak_bfs-n512-s29.tsv
836ce470d04417f6454b5fd93669b4eb6cac827a6cb060b4304522795be42e7c  weak_bfs-n512-s43.tsv
```
