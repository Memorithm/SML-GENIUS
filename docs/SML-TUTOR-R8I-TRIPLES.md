# SML-TUTOR R8i — three archived rules on one route

Call `Notebook::compact_three()` explicitly to search existing indexed
affine predicates sharing a guard. This pass does not query a teacher.
It stops after the first certified triple. Save a new pinned generation
after success. Existing admission APIs and snapshot format are unchanged.

For two distinct non-guard bits s and t, form the quadratic expression
x XOR s(x XOR y) XOR t(x XOR z). The fourth case s=t=1 yields x XOR y
XOR z. All inputs including this case must reproduce each distinct
assignment from all three slots. Require an indexed witness per slot.
Keep the first witness digest since all outputs match. Remap its leaves
and all revisions, pack the pages and release two slots. The moved
count includes revisions whose predicate changes in place.

Stop before exceeding 4,096 candidates or 256 full domains of internal
coordinate checks. A limited or unsuccessful pass leaves bytes unchanged.
Search order affects which candidates fit in this budget.

## Reproduce

```sh
cargo test --locked -p sml-core --lib triple_streams -- --nocapture
```

The synthetic bank has zero and three operations that each produce
their own nonzero value in just one quarter of the first byte. Targets
are masked parity on even second bytes within that quarter. The tests
exercise incomplete admission, insufficient search budget, incompatible
parities on constant operations and two positive controls where ordinary
batch compaction frees nothing. Each successful triple saves 184 bytes.

With 16 deterministic seeds, draw three distinct masks per fresh notebook
from six-bit masks with at least three set bits. The observed run admitted
36 of 48 lessons. Seven notebooks reached three slots and all seven
compacted to one. The other nine remained unchanged. After binary restore
all 36 admitted revisions matched their targets on 65,536 inputs each
(2,359,296 output checks). The twelve missing admissions are excluded
from playback and remain an acquisition limitation. The bank was designed
for compatible routing. This experiment does not estimate natural
compression rates or establish generalization beyond the finite domain.
