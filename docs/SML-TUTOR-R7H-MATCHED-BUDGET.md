# SML-TUTOR R7h matched R3-call budget — diagnostic

Physical archive: RemoteOps run 46973967691 attempt 3, artifact 15660275802, SHA-256 e11a3a21062ccb2741b4046a38aeb53d23248298a5ec1acaae31bc1fdcdffeec. Evaluation base 6d945124e7d710de419755760babcc36489656aa. On 2026-12-11, independent Python/NumPy replay of the pinned, audited physical banks (458752 semantic cases, no errors) measured the following. The known R7h target family contains 64 extensional triple compositions excluding singles. This is post hoc diagnostic evidence, not prospective confirmation.

Cost model: R6 skills cost 1,1,3,2 R3 macro invocations respectively; R7g branch, compose, repeat cost 3,3,2. A branch uses the maximum child cost; composition sums costs. Both arms permit arbitrarily many stored calls within the same additive worst-case R3-call cap. Distinct functions are exact 65536-byte output tables; only the lowest-cost representation is retained. This is a structural budget, not equal instructions, FLOPs, wall time or memory.

| Budget | R6 reachable | R7g reachable | R6 hits | R7g hits |
| --- | ---: | ---: | ---: | ---: |
| 1 | 2 | 2 | 0 | 0 |
| 2 | 7 | 7 | 0 | 0 |
| 3 | 20 | 21 | 8 | 8 |
| 4 | 53 | 58 | 20 | 20 |
| 5 | 137 | 156 | 38 | 38 |
| 6 | 351 | 417 | 51 | 51 |

Ablation: adding only compose/repeat preserves the exact baseline set and minimal costs; adding only the branch produces the exact enriched set and minimal costs at every tested budget. Gain at 6: 66 functions (+18.80%), zero additional known triple targets. The earlier 20 vs 53 result counted stored calls, not underlying R3 calls. No CPU timing, new acquisition, teacher invocation or production admission. Rust regression uses synthetic fixture banks.

The [local native replay of 2026-12-13](SML-TUTOR-R7N-CONTROL.md) reproduced every row and both ablations.
