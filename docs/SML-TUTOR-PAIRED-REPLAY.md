# Paired research replay after A26

Base commit `9c33356a3f8e1fe49d8a1332f24409de24204205`. Everything below is opt-in. The existing A26 image, episodic lesson format and default paths are unchanged. No promotion, write to live memory or automatic admission. Keep the noncommercial restrictions on the [episodic lessons](SML-TUTOR-EPISODIC.md). Keep weights, labels and journal contents outside Git.

## Evidence and updates

Build the two entry points and exercise restart, rollback, false attribution, aliases, a dated interval and a two-turn count with the original private images.

```bash
cargo build --locked -p sml-tutor --bin sml-tutor-a5 --bin sml-g25-campaign
bin=target/debug/sml-tutor-a5
bash scripts/episodic/check_experiments.sh "$bin" "$IMAGE" "$LESSONS"
"$bin" --episodic-read   "$IMAGE" "$A26_PIN" "$LESSONS" "$LESSON_PIN" epa "$JOURNAL"
"$bin" --supervised-read "$IMAGE" "$A26_PIN" "$LESSONS" "$LESSON_PIN" epa "$JOURNAL"
```

The second arm uses the same engine and journal. On plain questions it checks speaker attribution when a turn starts with a single capitalized name and a colon and at least two speakers recur. Requiring all cited turns to have the requested speaker can lose a correct report by someone else. The equipment check is deliberately small. It checks an explicit glossary, adjacent identifiers and the cited sentence. Similar objects outside this vocabulary, indirect references and changes of identifier remain unresolved. Lifetime needs one dated start and one dated failure of the same kind of device. The restricted inventory operator resolves a bare count in short histories (up to 16 statements) only against a unique previous owner count and returns both sources. Only simple count requests enter this operator. A trailing named month with an explicit year restricts the available observations before both count selection and reference resolution. Undated observations cannot justify a historical answer. Other period queries return to the original planner. These checks are rules. They are unsuitable for equipment control.

Compare the retrieved journal and a separate journal containing only the annotated supporting turns. Score the exact value and the exact set of source turns separately. A sentence ID is not a CCOS page ID. Preserve unanswerable examples and report lost correct answers, not only net accuracy. `--episodic-read` restores the previous behavior. `--a26-read` with the original arguments removes the episodic path.

## Learning numeric programs

Source [Dua et al., DROP, NAACL 2019](https://aclanthology.org/N19-1246/), [pinned parquet files](https://huggingface.co/datasets/ucinlp/drop/tree/95cda593fae71b60b5b19f82de3fcf3298c1239c/data), CC BY-SA 4.0. Name the files `drop-train.pq` and `drop-validation.pq`. The conversion requires PyArrow. It keeps unanimous unsigned integer labels and excludes validation overlap with any training section, normalized passage or query ID. It does not certify paraphrase independence.

```bash
mkdir -m 700 "$OUT"
python3 -I scripts/episodic/prepare_operations.py "$DATA" "$OUT"
train=6616c5fe3a2826d681468e838f09d603e34144344b0345a3f8b50468111cc44e
exam=d4627c978c71fc257f0070cb50adc1d9f7a32ee1cdf7fe8013e7333b92b31424
pin=322b7968e2d95f25ab445a638e3b1128bb89052c43916ccc3582b2fe51fe4582
"$bin" --numeric-fit "$OUT/train.tsv" "$train" "$OUT/frozen.smo"
"$bin" --numeric-eval "$OUT/frozen.smo" "$pin" "$OUT/validation.tsv" "$exam"
"$bin" --numeric-read "$OUT/frozen.smo" "$pin" "$NUMERIC_JOURNAL"
```

The numeric journal alternates one plain M row and one Q row with key `-`. This arm only handles questions known in advance to require a nonnegative integer. The separate 524,328-byte lesson is an integer perceptron with two disjoint feature spaces for program and operand ranking. It sums five epoch snapshots. Candidate programs read one digit-written integer, add two or compute an absolute difference. At most 48 mentions, six digits per mention, 16 KiB per passage, 2 KiB per question and 1,024 bytes of evidence. No inference-time access to the gold. The reader can mix units or output an irrelevant number. Its score is an internal exact comparison on the chosen slice, never an official DROP score.

TRAIN supervision requires exactly one execution yielding the target, distinguishing repeated positions. Even this can match by accident. All evaluation rows count, including unsupported ones. The diagnostic arrays are ordered read, addition and absolute difference. `first` uses fixed operations on the first mentions, with paired wins and losses. `unique` restricts only the decomposition into operation accuracy, operands given the operation and joint program recovery. Use an externally frozen split. Rejecting a byte-identical training file alone cannot prove independence.

## Joint argument ranking (AL6, opt-in)

Run `sml-tutor-a5 --numeric-fit-linked`. The unmodified `--numeric-fit` path still writes SMLOPS01. The new path writes SMLOPS02. The two formats have different lengths and are checked against the supplied SHA-256. The reader and evaluator select the matching input representation. In Rust, use `Selector::predict(question, passage)` for either layout. `Problem::new` constructs only legacy features. A selector refuses a mismatched problem.

```bash
bash scripts/episodic/check_numeric_links.sh "$bin"
"$bin" --numeric-fit-linked "$OUT/train.tsv" "$train" "$OUT/linked.smo"
linked=548151a1fa99f5ff3401285a46a1538bb9074649c7e35d3c9a1e8c53f873fabe
"$bin" --numeric-eval "$OUT/linked.smo" "$linked" "$OUT/validation.tsv" "$exam"
"$bin" --numeric-read "$OUT/linked.smo" "$linked" "$NUMERIC_JOURNAL"
```

The V1 operation projection stays unchanged. New unary features include the overlap with up to 64 question terms in the sentence and within six tokens, a preceding name cue and a following unit cue. For sums and absolute differences, a separate table of 16,384 signed integer weights scores joint features such as common unit, local coverage, sentence distance and year cues. Equal scores keep the earliest ordered pair. There are at most 48 mentions, hence at most 1,128 candidate pairs per binary choice. No target, candidate result, split or item ID enters the features. Name and unit cues can be wrong. Weak labels may also reward a coincidental derivation.

Internal CPU replay on 24 December 2026. Development used only the training subset. Group by normalized passage as in `prepare_operations.py`, take the first four bytes of SHA-256 as a big-endian unsigned integer and hold out remainder 1 modulo 5. This leaves 33,218 rows to fit and 8,308 for development. V1 scored 1,035. Adding mention features alone scored 1,067. Joint ranking scored 1,371. The held-out group has since been observed.

After fitting on the 41,526 training rows, both lessons used the same 9,257 unique programs. The operation projection (bytes 40 through 262183 inclusive) is identical. The V2 lesson costs 557,096 bytes, an increase of 32,768 bytes. Both fits reproduced its digest. Results are diagnostic on previously examined data.

| Single-passage numeric replay | Rows | V1 | V2 | Gains | Losses |
| --- | ---: | ---: | ---: | ---: | ---: |
| DROP filtered validation | 3,230 | 381 | 523 | 251 | 109 |
| SVAMP | 1,000 | 207 | 213 | 35 | 29 |

On the 705 uniquely derivable DROP cases, the correct operation count stays at 556. Given the right operation, the correct argument count rises from 212 to 263. Joint recovery goes from 159 to 218. Even V2 falls below an absolute difference of the first two numbers on SVAMP (232). No automatic arbitration or activation. Restore the exact V1 file and its original pin to roll back. Neither numeric arm updates A26 or the episodic lesson.

For [SVAMP, Patel et al., 2021](https://aclanthology.org/2021.naacl-main.168/), use [this frozen file](https://github.com/arkilpatel/SVAMP/blob/78e727689e1c1bebfc4be39c446898e8e10b0518/SVAMP.json). Preserve row order, collapse whitespace in Question and Body, then write Question, Body and the exact integer Answer separated by tabs, one LF per row. The resulting SHA-256 is `6a9d857e3a949f78dc9d727301ad2cb52dc2da206a95ad7cee5bb92882e13bdd`. For both datasets, compare V1 and V2 on the same plain journal. Each passage becomes one M line with session 0 followed by the corresponding Q line. Keep labels separate. Compare the exact integer after removing source tags and count abstentions as failures. Keep all inputs, labels, learned files and row-level results out of Git.

## G25 held-out examination and replay

Use the [progressive bank](SML-TUTOR-G25-CAMPAIGN.md) and the checkpoint reconstructed from the two actual in-image experts. The historical training checkpoint is different. Supply SHA-256 identities from a trusted source, an immutable inventory of previously exposed cases and families and two separate examiner panels. Start from complete blind pools. For paired loss measurement, restore labels for **every** row in the same order, including empty and wrong-language routes. Do not select only the successful or covered subset.

```bash
campaign=target/debug/sml-g25-campaign
"$campaign" coverage-independent "$PACKS" "$BANK" "$CHECKPOINT" "$ANCHOR" \
  "$BLIND_A" "$BA" "$BLIND_B" "$BB" "$HISTORY" "$HIST" "$OUT/coverage.tsv"
"$campaign" qualify-trial "$PACKS" "$BANK" "$CHECKPOINT" "$ANCHOR" \
  "$EXAM_A" "$EA" "$EXAM_B" "$EB" "$HISTORY" "$HIST" "$OUT/trial.tsv"
for arm in observe eligible; do
  "$bin" --g25-read "$IMAGE" "$A26_PIN" "$LESSONS" "$LESSON_PIN" \
    "$PACKS" "$BANK" "$OUT/trial.tsv" "$TRUSTED_RECEIPT_PIN" "$arm" "$JOURNAL"
done
```

Blind rows are language, family digest, premise and hypothesis, separated by tabs. Insert the ternary label before the premise for examination. The qualification log gives the full bank versus the silent bank by panel and language. This is distinct from individual leave-one-out effects. Each of the 25,000 rows must have at least two correctly routed families, one causal gain and zero losses **in each panel** to vote in the filtered arm. The receipt binds the bank, two anchors as one checkpoint, two panel identities and the exclusion digest. The receipt must be independently pinned. It is not a signature, a data provenance check or a certificate.

The replay affects only N hypotheses on the first retrieved CCOS passage. All routed experts are evaluated in both arms. Empty eligible sets preserve the observe readout. Q and R keep the original episodic route when a lesson is supplied. Pass `- -` to omit that reader. Compare both arms after removing the first column (elapsed time), restart and return to the original command. Reject changed or incomplete identities before reading the first journal row. The filtered path never mutates the SMG, SME, packs, examiner or service.
