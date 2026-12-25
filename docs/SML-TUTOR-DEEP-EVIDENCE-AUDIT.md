# Tutor deep evidence and learner-path repair

Base: accepted SML-GENIUS `0d093ffe1691a7d72c6499f7fd05dd332db6e9a8`
(#1368 NIR-03 and #1369 extended-context/Witness). The earlier evidence-only
qualification ran on the same seven #1369 blobs before merge. The grouped
connection candidate also passes the full workspace before publication.
Required exact-head CI/review remain mandatory.

## Findings and corrections

1. **Ungrounded NLI and actual premise budget.** Long-history
   `Conversation::judge` could build an empty premise when lexical
   retrieval returned no statements, yet learned hypothesis-only weights
   could yield a class. A long matching statement could also bypass the
   2,048-byte declared comparison budget. The repaired route distinguishes
   supported judgement (actual compared statements, sessions and bytes),
   Unknown (no retrieved evidence; an existing alternate reader may try)
   and terminal Refused (oversized or invalid premise/hypothesis; no
   arbitrary page-fragment fallback). No evidence is silently truncated
   or dropped. Punctuation-only hypotheses are refused. Standalone NLI
   reports abstention rather than a class without a premise.

2. **Evidence receipt.** The checked native journal previously returned
   zero bytes and no citations for every episodic NLI outcome. Emit the
   actual comparison receipt without altering the established class when
   the same valid premise is used. Native fallback's own classifier
   premise remains distinct from retrieved context; multi-page semantic
   aggregation is not claimed.

3. **Fragment annotation.** A reviewed annotation may target a single
   complete immutable observation, not the last split fragment of an
   oversized input. Require the archive page's turn start to equal its
   own index. Preserve the existing typed-claim restriction.

4. **Bilingual premise/hypothesis tokenization.** A single combined
   language decision could tokenize English contractions as French when
   the hypothesis is longer and French, or vice versa. Preserve historical
   combined parsing for ambiguous and same-language pairs; apply separate
   language choices only when the two sides have distinctly opposite
   evidence. The two-vote margin is an explicit conservative syntax guard,
   not a claim of optimal language identification. Both orderings are
   covered by a direct Pair regression test. Full real mixed-language
   semantic qualification remains necessary.

5. **SparseAnf identifiable support.** The maximal feasible monomial
   support can be singular because a nuisance variable is constant during
   TRAIN. For exact fits only, permit one smaller feasible support after
   the first exact fit fails, respecting full-rank and margin checks.
   The negative example with six inputs and a constant sixth variable
   formerly abstained; the corrected candidate recovered the rule from
   TRAIN and all 32 independent points where that variable changes.

6. **Compose exact portfolio.** Retain the successful historical
   portfolio selection. If it abstains, attempt a bounded alternative
   Compose strategy without the greedy factors, with the same per-fit
   budget and exact TRAIN and internal holdout requirements. Verify the
   final gate and prohibit an empty holdout. The reproducer with eight
   inputs and 100 TRAIN points formerly abstained; the alternate
   candidate succeeds on 100/100 TRAIN and 156/156 distinct independent
   points. No TEST labels select the model.

## Qualification

The evidence-only lot passed formatting, strict Clippy and 3,897
tests on Rust 1.89.0; zero failed and 22 ignored. With the opt-in NIR
connection, the grouped workspace passed 3,929 tests, zero failed and
22 ignored, strict Clippy and formatting. The actual CLI test
`episodic_nli_reports_actual_evidence_and_refuses_unavailable_premise`,
mixed-language Pair test, exact alternate Compose test and fragment
annotation refusal test are included. The controlled synthetic fixtures
do not assert real semantic improvement or throughput.

Next gates: same private A26 and SME, same independent panel and physical
host, separately report changed valid classifications, newly justified
abstentions, gains/losses, citations, retention, time and memory. Do not
reuse TEST for candidate selection. Do not connect or promote unqualified
R3, wide ANF, NIR or expert capabilities by merely loading their code or
artifacts.
