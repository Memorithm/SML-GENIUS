# A6 bilingual context experiment

Research commands added to the A5 binary. The original CLI stays available. A6 uses the unchanged full A5 science roster, source digest 53731ede6677ac54d8a3371fbf41e31f134a75976536913f1773eac968ec3d92, and the same A4 science TRAIN stream. Only this roster is accepted. Language comes from the source metadata. No language identification, Wikimedia, TEST, Testtest, deployment or Tutor certification is implied.

## Replay

Build with Rust 1.89.0. Use the private A5 archive containing science.tsv and both original counts.a5 files under A5. The A5 restoration script reconstructs train.bin and dev from the original A4 science archive. Use new output directories.

```bash
set -euo pipefail
cargo build --locked --release -p sml-tutor --bin sml-tutor-a5
bin=target/release/sml-tutor-a5
"$bin" --a6-fit A5/science.tsv data/train.bin banks | tee fit.log
pin=$(awk '$1=="A6_TRAIN_COMPLETE"{print $2}' fit.log)
"$bin" --a6-score A5/science.tsv banks "$pin" A5 data/dev score
```

Preserve the receipt digest from training separately from the bank directory. A completed fit records per-file digests in banks/COMPLETE. The scorer checks this receipt before and after evaluating. Use reports only when score/COMPLETE exists and the recorded hashes agree. An interrupted run must be retried in a new directory.

## Fixed design

The source roster bounds retained training text to 857,403,356 bytes. Up to eight CPU workers read the same in-memory source. Each owns one output bank. Within each language the training order is unchanged. History resets at every document boundary. Depth 8 uses the A5 learner separately in each language. Depths 16, 32 and 64 add 262,144 direct-mapped slots each with full byte suffix verification. Collisions can evict data. A miss backs off unchanged. Hits use the A5 six residual follower counters and retain at least half the shorter distribution. The serialized size is 364,906,702 bytes across both languages. A single mixed A5 model is smaller. Comparisons against A5 include extra capacity and do not isolate language routing.

The scorer reads both frozen A5 references and all four A6 depths on the same positions, starting with the third byte. dev.tsv contains bits per predicted byte by document, with slot match counts. Compare weighted means by total predicted bytes. The two cohorts are the original 83 pilot documents and the remaining 862 DEV documents in the pinned order. The latter have already been used for A5 validation. There is no independent test claim.

For each language separately, a depth must do at least as well as both A5 baselines in both cohorts. Among passing depths the lowest total negative log likelihood wins, with shorter contexts preferred for equal scores. KEEP_A5 leaves prior references unchanged. This is a DEV selection rule only. No router or production weights are changed. Roll back by omitting the new flags and retaining the existing checkpoints.

## Metadata-independent score

A document assigned to the French partition showed a high loss with the French bank and mostly English text. Keep every original label, document and score. This finding motivated an additional exploratory mixture on the same DEV data. The metadata and mixture policies have separate guard columns. The mixture uses both banks, requiring two prediction passes per document. It never uses the supplied language to predict. It starts with equal prior weight, and the next-byte weight of each bank is proportional to its likelihood on the prefix already read. The first two bytes are unscored as in A5.

For document losses a and b in bits, the total mixture loss is min(a,b) + 1 − log2(1 + 2^(-abs(a-b))). This follows by telescoping the ratios of consecutive prefix mixture probabilities. The scorer computes that equivalent stable total and tests it against a sequential calculation. The overhead relative to the better of these two banks is at most one bit per document. This bound gives no guarantee against either A5 baseline. DEV selection remains exploratory.
