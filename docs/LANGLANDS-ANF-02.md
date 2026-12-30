# Langlands ANF 02 — compile a frozen sparse prefix predictor

## Protocol before measuring speed

SML-GENIUS base `0716e0068d377a0195109789038cb0e265e5a959`. This is a separate
CPU inference experiment following ANF 01. Use the **original** byte predictor
with no permutation or new training objective. Fix alpha at 4. Prepare one
probability per observed prefix in a bounded binary trie. Missing branches
retain the last probability on the path. Storage cap 100,000 nodes, checked
before allocation. Keep the existing default and time compilation separately.

Use the same pinned [constantterm/gln](https://github.com/constantterm/gln/tree/9924a353b78b2920c20fdf585ae0e302d6206451)
TRAIN and VAL data only. The byte windows are from the Gaussian foundations
import closure. No evaluation split or new hyperparameter search. Train seed 0,
64 free gates, four lags, fan-in 6, 12 context bits, readout width up to 16,
one epoch with 16 proposals. One common snapshot and one sparse fit.

1. Require bitwise equality of all binary probabilities over all possible
   addresses, including unobserved ones, and the same number of contexts.
2. Warm each predictor once. Run six paired exact 256-way argmax evaluations
   of all 16,320 VAL targets, alternating order AB/BA on CPU. Require identical
   loss and accuracy every time. Report each elapsed time, the median paired
   speed ratio, compilation time, node payload and whole-process peak RSS.
3. Accept the performance experiment only if the median paired ratio
   (reference / compiled) is at least 2 and the compiled predictor wins at
   least five of six pairs. Any equality failure rejects the change.

Timing depends on shared host load. This is a local component comparison
and does not measure overall serving throughput. Roll back by retaining
`SparseByteReadouts::evaluate` and omitting compilation.
