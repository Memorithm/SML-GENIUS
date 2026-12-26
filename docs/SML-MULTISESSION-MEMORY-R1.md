# Multi-session memory R1: durable observations, cold reader and independent query

Base: SML-GENIUS 0583129f07ea99eed9dfa71536b8c31539083f2a (#1381).
Native entry: `sml-tutor-a5 --a27-memory-query`, the same checked
episodic/A26 (EPA) reader, with unchanged images and no new weights.
Rollback: keep the original `--a27-read` replay command and parent snapshot.
No default replay behavior is changed.

## Diagnosis

The existing A26/A27 journal is a benchmark stream: Q and N clear the
Archive, episodic Conversation, facets and generation; R retains them only
inside that invocation. Restarting a process has no native read-only
session snapshot interface. Replaying a historical file containing Q can
emit old answers and clear evidence; it is not an application memory
contract. This is separate from semantic quality: the previous public
episodic report gives only 9/72 equivalent answers on multi-session
questions in its held-out split; preferences 0/20. Its oracle supplied
evidence still gave only 102/280 equivalent answers overall. A durable
record alone does not solve multi-hop reasoning, correction, retrieval,
or answer grounding.

## Native, append-only versioned snapshots

The host selects the user scope and supplies an independently trusted
nonzero SHA-256 tenant identifier, parent pin, delta pin, byte budget and
new path. The file is not an access token; the host must already
authenticate the caller and authorize each input. A private Unix file
must be regular, single-linked, and inaccessible to group/other.
The parent header binds the tenant, previous snapshot pin (or
genesis), and the ordered nonempty delta digest/byte roster. Each whole
delta body is independently rehashed and each boundary verified at query. Inputs are never changed.

```text
sml-tutor-a5 --memory-snapshot-build TENANT_PIN MAX_BYTES PARENT|- PARENT_PIN|- DELTA DELTA_PIN NEW_SNAPSHOT
sml-tutor-a5 --a27-memory-query A26 PIN EPISODIC PIN SNAPSHOT PIN TENANT_PIN MAX_BYTES QUERY_FILE
```

All input pins are SHA-256, not signatures. The builder reads only M/D
observation records, rejects a previously applied exact delta and missing
or untyped author/date, validates the exact native Archive metadata and
capacity, writes an exclusive mode-0600 new file and fsyncs file and
directory before returning its SHA-256. A failure returns no pin; a
partial interrupted file must not be admitted. The caller must enforce
a single authorized publisher/current head and retain or explicitly
revoke earlier snapshots. The engine is not an authorization service
or a hostile-host filesystem sandbox. A stale parent is a separate
version, never implicitly promoted.

The canonical input row uses the existing A9 date/role convention:
`M<TAB>numeric-session<TAB>2026-04-02 (Thu) 09:00 user observation.`
D can retain its existing explicit numeric claim and valid/recorded
intervals. Unknown authors, question/control rows (Q/R/N/T/L/E/Z/H),
empty or repeated exact deltas and unpinned inputs refuse, not silently
drop. Repeated utterances within or across distinct deltas are preserved;
the host still owns stable event IDs and partial-overlap reconciliation. E/Z/H remain supported by the legacy reader; typed links and
annotations across durable versions are a separate future contract.

A query is one private UTF-8 file with a single question. An optional
two-line legacy clock/query form is T<TAB>valid-at<TAB>known-at then
Q<TAB>-<TAB>question, using the native typed claim's own integer axes.
The host supplies the exact clock again for each query, including after
restart. A lexical dated question on typed claims is refused without
both explicit clocks. Plain episodic questions may carry the existing
@YYYY-MM-DD date; no automatic equivalence between that lexical date
and a typed claim's units is assumed. It is not
stored in the snapshot, is not replayed as a fact, does not alter model
weights, and does not appear on the command line. The native reader
indexes the same pinned observations, validates the whole observed
snapshot's digest before emitting exactly one answer, uses the checked
episodic reader and the existing native/CCOS fallback; the model image
and episodic image both remain mandatory. A distinct engineering probe
requires no model image and cannot silently replace the full route.
No claims of encrypted storage, semantic generalization, throughput,
cloud deployment or autonomous learning.

## Engineering and physical qualification

The actual CLI engineering regression creates two separate snapshot
versions over three session IDs, queries each in fresh processes, and
verifies the cross-session duration and correction with exact citation
sessions, parent rollback and rejection of four drift/duplicate/tenant/
overwrite cases, untyped role, question rows, and missing A27 weights.
This is a contract test, not a representative model benchmark.

Next physical test: Thor only via RemoteOps. Use the retained SHA-pinned
historical LongMemEval-S journal and private A26/episodic images. Freeze
all input/model/code SHA and use the exact same question and observations
in paired cold processes. Report cases by question type, build/refusal
coverage, exact non-timing parity, answer/refusal/citation scores
separately, and total wall time/RSS including model load and two-phase
snapshot creation. No gold answer or oracle turn enters inference.
The provided `scripts/episodic/qualify_multisession_cold.py` runs the full
500-case historical roster in separate cold processes, constructs the
snapshot in two sequential transactions when multiple session boundaries
exist, alternates baseline/candidate order and refuses any non-timing
output difference. It scores the frozen gold only after the prediction
phase and reports per-type exact answers and refusals, aggregate child
RSS and p50/p95 including load; raw outputs stay private. It has not yet
run with the actual private images. Example, after admitted host gates:

```bash
python3 -I scripts/episodic/qualify_multisession_cold.py \
  --reader "$READER" --reader-sha "$READER_SHA" \
  --image "$A26" --lessons "$EPISODIC" \
  --journal "$LONG_IN" --gold "$LONG_GOLD" \
  --max-case-bytes "$AUTHORIZED_BYTES" --timeout "$AUTHORIZED_TIMEOUT" \
  --output "$NEW_PRIVATE_OUTPUT"
```

The historical data is a retention comparison, not a new held-out test.
Do not declare higher quality merely from storage continuity. Next
scientific lot: independently frozen FR/EN multi-session histories,
including cross-session entity/relationship chains, temporal corrections,
contradictions, preferences, and abstention. Compare with oracle
evidence to isolate retrieval vs decoder and preserve earlier facts.
Versioned index reuse, revocation and compaction are follow-on gates;
the current implementation reconstructs the index from the snapshot
on every process and copies the parent when extending. This deliberately
does not claim incremental I/O or unlimited retention.

## FR

Le journal de rejeu réinitialisait la mémoire après Q/N. Le nouveau
chemin garde les observations dans des instantanés privés et vérifiés,
puis lit une seule question dans un nouveau processus, sans la mémoriser
comme fait. Il conserve les sessions, rôles, dates, preuves et corrections.
Le chemin A27 normal et les poids historiques ne changent pas. La
persistance est une condition nécessaire, pas une preuve d'amélioration
de compréhension : celle-ci exige les panels réels et une épreuve
indépendante. Pas de nouvelle admission, de service ni d'entraînement.

### Next scientific breakdown

An answer-only score or a comparison with unequal proof budgets does
not establish fully justified multi-session reasoning. Supplying gold
passages is a necessary diagnostic to distinguish recall from composition.
For the next phase use the existing paired-replay scoring contract,
same reader and evidence budget, four distinct arms: historical,
persisted full history warm, its cold reopen, and annotated evidence.
Record any/all supporting sessions, exact answer AND all required turns,
refusals without dated or undated citations, p50/p95 load/retrieval/
answer, and oracle overflow separately. Leave the old 500-case replay
as a transport/retention guard, not a new held-out or reader-quality
claim. Plain M has no shared typed fact ID for paraphrased corrections;
the next graph/provenance step must learn or verify that relation rather
than equate lexical overlap with identity.
