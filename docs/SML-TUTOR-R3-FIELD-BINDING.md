# Paired R3 field binding on the checked reader

Research only, opt in. The independent panel was frozen at `eb807c63153145e09184605c52d3ee13557f5dcd`.
No change to the A26 image, the episodic store, the Q4 checkpoint, the
two-byte atlas geometry, existing exact-lag controls, or any default.
This covers a narrowly specified literal relation. General language
understanding and promotion require separate evidence.

## Executable paths

Build with Rust 1.89.0 and the locked workspace.

```sh
cargo build --locked --release -p sml-core --bin sml-r3-context-window-probe
cargo build --locked --release -p sml-tutor --bin sml-tutor-a5
target/release/sml-r3-context-window-probe --binding-uniform
target/release/sml-r3-context-window-probe --binding-q4 "$CHECKPOINT" "$Q4" "$METRICS" "$MANIFEST"
target/release/sml-tutor-a5 --a26-read "$IMAGE" "$PIN" "$LESSONS" "$LESSONS_PIN" "$JOURNAL"
target/release/sml-tutor-a5 --a27-read "$IMAGE" "$PIN" "$LESSONS" "$LESSONS_PIN" "$JOURNAL" \
    --r3-binding "$CHECKPOINT" "$Q4" "$METRICS" "$MANIFEST"
```

All five pins are independently supplied SHA-256 values. The last option
also works with the checked five-argument A26 profile. The historical
six-argument grammar is unchanged. Removing the option restores the previous
route. The existing `--a27-r3-read` lexical L profile remains separate.

In the checked reader, a single plain D document and a Q or R question
can exercise this operator. Columns are separated by tabs. Q consumes the
archive, R keeps it. For example, a D body of `Le code de transfert vert est valide`
admits the following two questions, with the shown form of French quotation
marks, exact spacing and case.

- Après «Le code de transfert», le mot est-il «vert» ?
- After «Le code de transfert», is the word different from «vert»?

Both polarities exist in both languages. These are exact next-word queries.
A value must be one full whitespace-delimited symbol made up of alphanumerics,
underscores and hyphens. The anchor must be unique. Unsupported questions
retain the ordinary reader. A recognized request with inadequate evidence
abstains. No NLI classification, automatic study or interaction with NIR.
Do not use the frame probe's single-byte codec on natural documents.

## Where the decision comes from

1. The frozen parent supplies the log probability ratio of the two first
   answer bytes. The field verifier uses the common answer delimiter
   `": "`. This is a fixed lexical prior per language. The document
   distinction comes from the new symbolic operation.
2. TRAIN must vary both fact and request. Four observations form a complete
   truth table. A tied, missing, constant or conflicting relation is rejected.
   The inductive bias is invariance to renaming values. The encoder assigns
   two one-hot labels in lexical order. The learned positive cells become
   degree-two GF(2) monomials evaluated by the existing ANF engine. The
   supported relations are equality and inequality. The field reader
   instantiates them using eight authored pairs, with no labels from the
   journal. Parsing the explicit question form supplies the polarity.
3. The selected relation adds or subtracts log2(1 + supporting observations)
   to the parent's log odds. This Laplace-smoothed vote assumes matching
   within a typed schema. It is not a calibrated probability of truth.
   An incompatible posterior or tie abstains. A strong prior can veto a
   result, never reverse the claim into an unsupported answer.
4. The window probe separately derives fact and question anchors from
   crossed TRAIN histories. It reuses the original French and English DEV
   inputs and uses one complete TRAIN quartet per language. This changes
   supervision relative to the old fixed-question experiment. An inverted
   question is no longer an unseen instruction. The frame parser is a
   diagnostic, not an unrestricted parser in the checked reader.
5. The common locator widens the suffix search from 64 to at most 65,536
   bytes with UTF-8 safe boundaries and overlapping cue lookahead. It still
   checks older intervals for ambiguity. The reported radius measures where
   evidence was found, not the total bytes read. There is no 1,152-byte
   correctness constant.
6. For Q/R, the checked EPA reader opens both original images and reassembles
   one plain D turn from digest-checked overlapping pages. The A26 selector
   runs on the quoted cue alone. A fully covering page must occur among its
   first 64 ranked pages, within the existing evidence byte budget. Its
   digest and exact text are checked again before the ANF vote. Multi-record,
   typed and temporal cases abstain. The confirmed answer contains a
   zero-based page reference in column seven. A refusal has none.

The scope is limited to 160 pages per record, 4,096 recognized questions
and 128 MiB of reconstruction reads per session. A complete run requires
the terminal `R3_FIELD_COMPLETE` receipt and immutable parent verification.
Scored rows, monomial evaluations, vetoes, changes relative to the prior,
maximum radius, reconstructed bytes and Q4 page loads are separate counters.

## Interpretation and rollback

On the historical authored bilingual probe with a uniform prior, 128/128
quartets completed, compared with 128/128 direct and 0/128 inverse pairs
in the fixed-question 512-byte control. The original score and its training
regime remain separately executable. A deterministic exact string lookup
is already sufficient for a well-posed literal field. Measure the added
value of the prior separately. Even a perfect literal result cannot justify
general QA, factual trust in a language prior, or new A27 weights.

Qualification must also compare verified document citations, out-of-scope
questions, contradictory evidence and unchanged historical outputs on the
same binary and images. No guarded TEST split is needed. All changes are
session-scoped. Discard the process and omit the flag for rollback.

## Optional balanced label reference

The parent only sees two delimiter bytes. Within one crossed TRAIN
quartet all four rows have the same delimiter and answer alphabet, with
two examples of each class. A sufficiently large constant preference for
a letter can therefore veto half the claims, regardless of the fact.
The raw option above remains the control. Compare it with

```sh
target/release/sml-r3-context-window-probe --binding-centered-uniform
target/release/sml-r3-context-window-probe --binding-centered-q4 "$CHECKPOINT" "$Q4" "$METRICS" "$MANIFEST"
target/release/sml-tutor-a5 --a26-read "$IMAGE" "$PIN" "$LESSONS" "$LESSONS_PIN" "$JOURNAL" \
    --r3-binding-centered "$CHECKPOINT" "$Q4" "$METRICS" "$MANIFEST"
```

The centered option requires a valid crossed relation. Before DEV it
freezes the parent log probabilities of both possible first bytes at the
TRAIN delimiter. The frame uses its learned suffix. The document reader
uses its declared response delimiter, separately for both polarities and
languages. Subtract the null log odds from the observed log odds before
adding the signed field evidence. Require the exact delimiter, ordered
answer bytes and bit-identical parent probabilities. Missing references
and drift are errors. Ambiguous or absent evidence still cannot vote.
The checked reader emits R3_FIELD_CENTERED with the reference count and
number of verified scores. The earlier options and default stay unchanged.

This is conditional calibration for a balanced, closed relation. A
two-byte prior with an identical suffix provides exactly zero net
discrimination after subtraction. The result isolates the field and ANF,
and cannot establish a semantic gain from lexical weights. Never apply
this reference to open-ended generation or an unbalanced class prior.
Compare against raw and uniform controls on the identical development
questions. Do not select any thresholds from those answers.
