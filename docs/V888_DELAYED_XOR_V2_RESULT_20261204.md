# V888 delayed-XOR, protocol v2 — result (2026-12-04)

Protocol `sml.v888-delayed-xor/v2`, declared before the run in
`docs/V888_DELAYED_XOR_V2_PROTOCOL.md` (SHA-256
`6f829a661363233c02d88486f723f11805574e0cffe527884665fc041d00e7b5`, printed by
all 12 case files). One run, no re-runs, analysis exactly as declared.

- Thor run: scirust Actions run 47397105486 (workflow
  `v888-delayed-xor-sml-thor.yml`, `protocol=v2`), runner
  `tarek-scirust-arm64-04`, aarch64, Rust 1.89.0.
- SML commit: `98c53190f33990cc8bfcec35ec7903f8e9de8878` (declaration commit);
  `cargo test --release -p sml-core --lib v888_`: 25 passed on Thor.
- Binary SHA-256: `a23479c7e05f54c71eb9568fcd516e4bec7cd29bfe214a2bdd7cb23920eb4ea5`.
- Inputs: the 12 BOOL-0.2a cases, read from the hash-verified Thor cache and
  re-verified after the run.

## Summary

1. **v2 removes the v1 representability limit.** The exact GF(2) span test
   puts `b[t]` in span on 12/12 cases for every arm, and the target and
   `a[t-d]` on 9–11/12 cases (v1: 0/60).
2. **The affine Boolean rail solves delayed XOR with the GF(2) readout**:
   reference mean held-out accuracy 0.87–0.92 across delays 1–8, ≥ 0.6 on 9–10
   of 12 cases, maximum 1.000. The 2–3 cases below 0.6 match the count of
   cases where the target is not in span (the summary does not pair them case
   by case).
3. **No advantage for the reference topology.** The best matched control is
   higher on average (≈ 0.96) and the reference beats it on 0–1 of 12 cases per
   delay. The span counts are also equal or higher for the controls.
4. **The nonlinear rails stay at chance** (Boolean parity/AND except one case at
   delay 1, integer event, LIF: means 0.47–0.54, no case ≥ 0.6), and so does the
   ridge-threshold readout on every rail, including the shift register (≈ 0.5).
   XOR of two bits is not linearly separable, so this readout cannot express it.
5. Controls behave as declared: shift register + GF(2) = 1.000, no reservoir ≈ 0.5.

`topology_advantage_claim=false biological_claim=false promotion=false`.

## Exact GF(2) span (affine rail), cases in span out of 12

| arm | target (d = 1, 2, 3, 4, 6, 8) | `a[t-d]` (same delays) | `b[t]` |
|---|---|---|---:|
| reference | 10, 9, 9, 9, 9, 9 | 10, 9, 9, 9, 9, 9 | 12 |
| edge_count | 10, 10, 10, 9, 9, 9 | 10, 10, 10, 9, 9, 9 | 12 |
| degree | 11, 11, 11, 11, 11, 11 | 11, 11, 11, 11, 11, 11 | 12 |
| degree_reciprocal | 11, 10, 10, 10, 10, 10 | 11, 10, 10, 10, 10, 10 | 12 |
| degree_reciprocal_block | 10, 10, 10, 10, 10, 10 | 10, 10, 10, 10, 10, 10 | 12 |

## Full summary as printed on Thor

Controls (mean over cases):

| control | readout | delay | mean acc |
|---|---|---:|---:|
| control_no_reservoir | gf2_affine | 1 | 0.5146 |
| control_no_reservoir | gf2_affine | 2 | 0.5059 |
| control_no_reservoir | gf2_affine | 3 | 0.4795 |
| control_no_reservoir | gf2_affine | 4 | 0.4639 |
| control_no_reservoir | gf2_affine | 6 | 0.5156 |
| control_no_reservoir | gf2_affine | 8 | 0.4746 |
| control_no_reservoir | ridge_threshold | 1 | 0.5146 |
| control_no_reservoir | ridge_threshold | 2 | 0.5283 |
| control_no_reservoir | ridge_threshold | 3 | 0.4922 |
| control_no_reservoir | ridge_threshold | 4 | 0.4639 |
| control_no_reservoir | ridge_threshold | 6 | 0.4844 |
| control_no_reservoir | ridge_threshold | 8 | 0.5000 |
| control_shift_register | gf2_affine | 1 | 1.0000 |
| control_shift_register | gf2_affine | 2 | 1.0000 |
| control_shift_register | gf2_affine | 3 | 1.0000 |
| control_shift_register | gf2_affine | 4 | 1.0000 |
| control_shift_register | gf2_affine | 6 | 1.0000 |
| control_shift_register | gf2_affine | 8 | 1.0000 |
| control_shift_register | ridge_threshold | 1 | 0.4814 |
| control_shift_register | ridge_threshold | 2 | 0.5195 |
| control_shift_register | ridge_threshold | 3 | 0.4912 |
| control_shift_register | ridge_threshold | 4 | 0.4746 |
| control_shift_register | ridge_threshold | 6 | 0.4824 |
| control_shift_register | ridge_threshold | 8 | 0.4951 |

Reservoir rails (12 cases): mean reference, mean best matched control, cases with reference > best control

| rail | readout | delay | ref | best ctrl | ref>ctrl | ref>=0.6 | ref max |
|---|---|---:|---:|---:|---:|---:|---:|
| boolean_affine | gf2_affine | 1 | 0.9174 | 0.9596 | 0/12 | 10/12 | 1.0000 |
| boolean_affine | gf2_affine | 2 | 0.8793 | 0.9619 | 0/12 | 9/12 | 1.0000 |
| boolean_affine | gf2_affine | 3 | 0.8777 | 0.9588 | 1/12 | 9/12 | 1.0000 |
| boolean_affine | gf2_affine | 4 | 0.8792 | 0.9591 | 0/12 | 9/12 | 1.0000 |
| boolean_affine | gf2_affine | 6 | 0.8757 | 0.9596 | 0/12 | 9/12 | 1.0000 |
| boolean_affine | gf2_affine | 8 | 0.8707 | 0.9598 | 0/12 | 9/12 | 1.0000 |
| boolean_affine | ridge_threshold | 1 | 0.5021 | 0.5185 | 1/12 | 0/12 | 0.5596 |
| boolean_affine | ridge_threshold | 2 | 0.5001 | 0.5227 | 2/12 | 0/12 | 0.5264 |
| boolean_affine | ridge_threshold | 3 | 0.5001 | 0.5178 | 1/12 | 0/12 | 0.5176 |
| boolean_affine | ridge_threshold | 4 | 0.4947 | 0.5071 | 3/12 | 0/12 | 0.5361 |
| boolean_affine | ridge_threshold | 6 | 0.4938 | 0.5167 | 2/12 | 0/12 | 0.5146 |
| boolean_affine | ridge_threshold | 8 | 0.5003 | 0.5115 | 2/12 | 0/12 | 0.5244 |
| boolean_parity_and | gf2_affine | 1 | 0.5399 | 0.5968 | 2/12 | 1/12 | 1.0000 |
| boolean_parity_and | gf2_affine | 2 | 0.4959 | 0.5612 | 1/12 | 0/12 | 0.5332 |
| boolean_parity_and | gf2_affine | 3 | 0.4960 | 0.5591 | 1/12 | 0/12 | 0.5127 |
| boolean_parity_and | gf2_affine | 4 | 0.4957 | 0.5110 | 2/12 | 0/12 | 0.5283 |
| boolean_parity_and | gf2_affine | 6 | 0.5028 | 0.5144 | 3/12 | 0/12 | 0.5322 |
| boolean_parity_and | gf2_affine | 8 | 0.5061 | 0.5243 | 2/12 | 0/12 | 0.5312 |
| boolean_parity_and | ridge_threshold | 1 | 0.5013 | 0.5181 | 4/12 | 0/12 | 0.5264 |
| boolean_parity_and | ridge_threshold | 2 | 0.4972 | 0.5164 | 2/12 | 0/12 | 0.5215 |
| boolean_parity_and | ridge_threshold | 3 | 0.4923 | 0.5155 | 0/12 | 0/12 | 0.5098 |
| boolean_parity_and | ridge_threshold | 4 | 0.4980 | 0.5086 | 2/12 | 0/12 | 0.5215 |
| boolean_parity_and | ridge_threshold | 6 | 0.4986 | 0.5205 | 2/12 | 0/12 | 0.5195 |
| boolean_parity_and | ridge_threshold | 8 | 0.4961 | 0.5186 | 0/12 | 0/12 | 0.5166 |
| integer_event | gf2_affine | 1 | 0.5084 | 0.5216 | 0/12 | 0/12 | 0.5146 |
| integer_event | gf2_affine | 2 | 0.5020 | 0.5260 | 0/12 | 0/12 | 0.5059 |
| integer_event | gf2_affine | 3 | 0.4893 | 0.5046 | 0/12 | 0/12 | 0.5107 |
| integer_event | gf2_affine | 4 | 0.4663 | 0.4766 | 1/12 | 0/12 | 0.4873 |
| integer_event | gf2_affine | 6 | 0.5103 | 0.5212 | 1/12 | 0/12 | 0.5254 |
| integer_event | gf2_affine | 8 | 0.4815 | 0.4949 | 1/12 | 0/12 | 0.5137 |
| integer_event | ridge_threshold | 1 | 0.5143 | 0.5156 | 1/12 | 0/12 | 0.5225 |
| integer_event | ridge_threshold | 2 | 0.5203 | 0.5251 | 0/12 | 0/12 | 0.5283 |
| integer_event | ridge_threshold | 3 | 0.4980 | 0.5077 | 1/12 | 0/12 | 0.5371 |
| integer_event | ridge_threshold | 4 | 0.4704 | 0.4959 | 1/12 | 0/12 | 0.5107 |
| integer_event | ridge_threshold | 6 | 0.4887 | 0.5034 | 1/12 | 0/12 | 0.5156 |
| integer_event | ridge_threshold | 8 | 0.4930 | 0.5120 | 0/12 | 0/12 | 0.5000 |
| lif | gf2_affine | 1 | 0.5017 | 0.5028 | 5/12 | 0/12 | 0.5205 |
| lif | gf2_affine | 2 | 0.5051 | 0.5068 | 4/12 | 0/12 | 0.5107 |
| lif | gf2_affine | 3 | 0.5131 | 0.5166 | 2/12 | 0/12 | 0.5889 |
| lif | gf2_affine | 4 | 0.4694 | 0.4783 | 1/12 | 0/12 | 0.4873 |
| lif | gf2_affine | 6 | 0.4902 | 0.5021 | 0/12 | 0/12 | 0.5156 |
| lif | gf2_affine | 8 | 0.5096 | 0.5140 | 1/12 | 0/12 | 0.5215 |
| lif | ridge_threshold | 1 | 0.4913 | 0.5044 | 1/12 | 0/12 | 0.5078 |
| lif | ridge_threshold | 2 | 0.5012 | 0.5105 | 4/12 | 0/12 | 0.5391 |
| lif | ridge_threshold | 3 | 0.5146 | 0.5140 | 3/12 | 0/12 | 0.5410 |
| lif | ridge_threshold | 4 | 0.4674 | 0.4789 | 2/12 | 0/12 | 0.4854 |
| lif | ridge_threshold | 6 | 0.4862 | 0.4907 | 2/12 | 0/12 | 0.5176 |
| lif | ridge_threshold | 8 | 0.5054 | 0.5158 | 1/12 | 0/12 | 0.5215 |

topology_advantage_claim=false biological_claim=false promotion=false

## Reading (per the declared rules)

- Representable: yes for every arm and delay (target in span on ≥ 9 cases).
- Above chance: affine rail + GF(2) on 9–10/12 reference cases. All other
  rail/readout pairs: no case ≥ 0.6, except Boolean parity/AND + GF(2) at d = 1
  (1/12).
- Reference vs controls (descriptive): no advantage. Degree-preserving controls
  are at least as good.

What this changes for V888-BOOL: the harness now measures delayed memory
instead of history mixing, and the result is that the BANC-derived reference
graph gives no edge over its matched controls on this task. A topology claim
would need a new, separately declared confirmatory protocol (for example
nonlinear readout or weighted dynamics), and nothing here suggests one.

## Evidence hashes (`results.sha256`)

```
03c69f8678cd07d8c3efb374a934384c72adfa99fe9ee9f68ba0421c1cd910ce  ranked-n2048-s17.tsv
a47f5a1030d8e29cf2d3100855803127ba2cd0a55df16876d73792a652127b33  ranked-n2048-s29.tsv
2182280d9ec74838c90a19a2d30c8a1f76924e7137e82549f794db3678083fb2  ranked-n2048-s43.tsv
7acdedc5518d385826457a77ac0e7fdebf54b547fcb93681bcad95aabdef3c64  weak_bfs-n128-s17.tsv
05a0930a6cbd2cee1319a6fd36fd099eb7cc8f4d6e0010335ea813de10b7136b  weak_bfs-n128-s29.tsv
d4ca2b032fed9fc634d8eeef20b0aa0525d3aaae32e60e5c403f3848cd081b32  weak_bfs-n128-s43.tsv
5c6935b998d3d3d1e9e5770113b15d3fe224b8b56f59f041576e6adf641a6b3a  weak_bfs-n2048-s17.tsv
66481bcb8363090e511c52c8e19fe5fe458c176972fb67fdc2d5ea0971333432  weak_bfs-n2048-s29.tsv
04fa77958f0e4006349bbaeda8efc0f9690d1f49cae3efc5a1f0d6a524b300cf  weak_bfs-n2048-s43.tsv
f95af9e63e8bb7c7e6cfb3151914b956a83617020322f4e3217a0d3efdfd6895  weak_bfs-n512-s17.tsv
8433f6cf6b79eaf6df1d5cdafb7490bbdbee7adb9c4df5ece522932811a13c0d  weak_bfs-n512-s29.tsv
37291e7a2abeae3b876d123b9630b6a5c23703ce47cf5ffe107c77edebca111d  weak_bfs-n512-s43.tsv
```
