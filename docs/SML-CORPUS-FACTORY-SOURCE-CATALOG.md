# Corpus Factory: immutable source catalogs and native preparation

This is a preparation layer for SML-TUTOR, not an admission or training command.
The native Rust index and language observer remain authoritative for their
respective bounded operations. DataTrove-shaped JSONL is the exchange format.

## Source profiles

The controller accepts exactly one complete, explicitly named profile:

- `bilingual-base-v1`: the 48 exact French Science Commons source parts and
  the complete pinned DGT-Acquis window chain.
- `french-parliament-supplement-v1`: the exact 16th-legislature debate archive
  and both archived written-question editions (15 and 16).
- `bilingual-plus-french-parliament-v1`: all four source catalogs, not a
  replacement or an implicit expansion of any previously approved intake.

Each catalog, source stage, JSONL shard, R0 projection, body, native binary,
language observation and R1 receipt is pinned. Missing, aliased or mutated
inputs fail closed. For an interrupted run, each existing batch must pass the
independent R0 projection and body census. Both native binaries then execute
again in a temporary private directory; all five actual output files must
match before reuse. This extra replay cost is intentional. A locally
self-consistent re-pin of the index and its receipts is not enough. An exact
disk-backed identity roster rejects any repeated document ID across sources.
This does not replace global raw, normalized or near-duplicate reconciliation.

The controller checks disk and inode headroom before materialization, outputs
a canonical source order and R1 segment roster, and reports the existing
global index and near-join caps explicitly. An over-cap corpus is not
silently split into falsely independent cohorts. No rights decision, temporal
exposure decision, model modification or remote operation is made here.

## French institutional sources

The official Assemblée nationale open-data pages state commercial reuse and
adaptation are allowed subject to attribution. The archive URLs, publisher
update dates, published MD5 values and observed SHA-256 are frozen in the
two source adapters:
[debates, 16th legislature](https://data.assemblee-nationale.fr/archives-16e/debats),
[written questions, 15th](https://data.assemblee-nationale.fr/archives-anterieures/archives-15e/questions-ecrites),
[written questions, 16th](https://data.assemblee-nationale.fr/archives-16e/questions/questions-ecrites),
[license](https://data.assemblee-nationale.fr/licence-ouverte-open-licence).

The debate adapter retains only official paragraph texts with explicit
dispositions. The written question adapter preserves the original
question and the government reply, with the respective publication dates.
It does not invent an answer or imply the historical reply is currently
true. No-answer, multiple-version, unsupported markup/table, contact-pattern,
short and repeated normalized pair cases are withheld explicitly. Speaker
and elected-official identity metadata are not copied into the candidate.
Neither the contact guard nor source-level license metadata establishes
complete personal-data clearance or rights to all underlying content.

The same institutional author group is retained for both sources and both
editions. Do not assign their subsets to different independent TEST and
TRAIN roles merely because archive dates or source kinds differ.

### Real isolated preparation observations (not admitted)

| Source | Raw archive bytes | Source records | Candidate documents | Candidate body bytes |
|---|---:|---:|---:|---:|
| AN debates 16e | 57,553,703 | 605 sessions / 337,041 paragraphs | 2,685 | 116,123,917 |
| AN written QA 15e and 16e | 156,630,655 | 64,375 records | 44,116 | 213,793,852 |

All candidate rows passed the existing R0 shape and byte checks. Complete
cold source-stage replay matched every output file (31 and 64 respectively).
For QA, 209,999,876 bytes are normalized original text, the rest is explicit
historical date/role labels. The candidate Q/A pair is not an expert-verified
training target. 18,299 no-answer, 1,395 contact-pattern, 500 markup/table,
33 multiple-version, 17 short and 15 duplicate-pair source records were
explicitly withheld.

The data themselves are not checked into GitHub. The CI path runs authored
synthetic fixtures, both native binaries, a real re-execution and a repinned
negative, never the source archives. These observations are bounded local
preparation results, not a 5 GB admitted corpus, a model score, or a Thor
training result.

FR : sources officielles d'appoint, profils fermés, reprise vérifiée,
inventaire global d'identités et rejet des reçus repinnés. Aucun
apprentissage ni admission implicite.

### Real native verification of the French supplement

Using the exact accepted SML tree and Rust 1.89, all 91 source shards were
processed by the real R0 adapter, R1 index and native Whatlang observer.
The guarded detector matched 46,658 of 46,801 declared French documents,
326,823,840 of 329,917,769 body bytes. The other 143 abstained or did not
match. The two first batches also passed real cold replay. This is measured
language agreement, not human language-comprehension or domain validation.

The real hierarchical index merged 91 segments through three intermediate
segments into one immutable index. All 280,806 postings were retained.
An independent checker verified the entire source ID roster, raw and
provenance keys, row bindings, and all 95,679 emitted star edges. The
institutional author group creates exactly one connected component
covering the entire 46,801-document supplement. This correctly prevents
pretending these archive editions are independent evaluation families.
Near duplicates, complete exposure history, independent held-out sources
and rights/PII admission remain unresolved.

## Pre-pair capacity mode

`sml-corpus-prefix-external --capacity-only` computes the same pinned
five-gram sets as the exact near join without writing the vectors/postings
or generating a pair. It reports exact cumulative vector and pre-pair
posting bytes for ordinary and rare-first order, plus partition bounds,
against the caller's declared budgets. A fit is not a full work/storage
proof; the pair phase remains unobserved, with the original fail-closed
limits unchanged. The mode cannot return a completed near join.
The synthetic CI fixture compares counts with both actual prefix join
modes, requires their exact pair output to agree, and verifies a tiny
budget, wrong digest and undefined short-input refusal.

On the complete real French supplement, the capacity-only run counted
48,237,853 per-document distinct five-grams and 9,675,701 prefix entries,
no short documents. Exact pre-pair cumulative writes were 1,891,936,587 B
in ordinary order and 5,558,013,415 B in rare-first order, before candidate
pair records and results. The latter fails a 3 GiB spool budget even
though the 10,686,160 B upper bound for a posting partition fits the
512 MiB partition limit. The declared capacity verdict is therefore
fail-closed for this envelope; pair work and required total spool remain
unproven. Do not extrapolate these archive-specific counts to another
corpus or partition away cross-source links.

A bounded real run of the accepted ordinary-order join refused at
`prefix collision visit cap` (100 million visits), without a committed
near-pair artifact. This is a measured limitation of that work envelope,
not a reason to raise it blindly.

The new `--collision-census` preflight measures exact prefix-bucket
frequencies and length-admissible pair **occurrences** without generating
pairs. It calculates the binomial collision counts and uses sorted lengths
with a two-pointer threshold, rather than a quadratic loop over candidate
pairs. It supports both ordering contracts. In rare-first mode it stores
compact ordinal rank records instead of repeating all 32-byte shingle
hashes, rereads the pinned body, and uses the sorted vector's ordinal as
the hash-tie order. This census writes no vector file; it deletes only
its private scratch partitions and emits a separate receipt. The synthetic
fixture checks exact visit and occurrence parity with actual ordinary and
rare-first joins, including varying lengths and shared prefixes; both
preflight flags together or an insufficient census spool are refused.
A census is not a full exact-pair verification or a training decision.

The real French supplement's ordinary census counted 317,024,859 prefix
visits and 122,067,722 length-admissible pair occurrences. Both exceed the
existing 100-million cap. Rare-first counted 1,625,308 visits and 1,600,101
occurrences (approximately 195x and 76x fewer, not measured speedups);
maximum prefix bucket frequency falls from 17,751 to 54. Its compact
census wrote 2,856,693,592 cumulative bytes without storing vector files.
Actual pair verification work was still unobserved by the census.

The explicit `--compact-rare-first` join uses the identical rare prefix
contract and the original pair-verification phase. It first completes
the compact frequency census. If existing collision caps would be
exceeded, it refuses before vectors or candidate pair records are written.
After removing the owned rank/all-posting files, it rereads the same
source bodies and recreates the exact vector file in original identity
order. It compares actual enumerated visit and occurrence counts with the
census before exact verification. This opt-in path retains the legacy
ordinary and rare-first interfaces and never changes their default caps.
The synthetic compact join returns identical exact-pair bytes, candidate
counts, comparison work and short-document ledger as legacy rare-first,
while reducing cumulative spool writes by 24 bytes per retained five-gram.
Cumulative spool and peak allocated scratch are distinct resource budgets.

### Real compact full near join and independent positive check

The bounded compact rare-first join completed in 152.068 s in the isolated
local CPU environment, over the complete 46,801-document French supplement.
It visited 1,625,308 prefix collisions and emitted 1,600,101 length-admissible
candidate occurrences, exactly matching the independent census. There were
31,877 distinct candidate pairs, 8,652 verified positive pairs and
32,329,981 exact set-comparison steps. Cumulative spool writes were
4,414,230,554 B. These are actual measured operations, not a model score or
a hardware speedup comparison. The input roster, body bytes and complete
exact near result were pinned. The separate native R2 exact threshold
checker reverified all 8,652 positive pairs in three exhaustive ledger
slices (4,096 + 4,096 + 460), zero rejected, with identical reassembled
pair bytes. It does not independently establish that an arbitrary proposed
pair list is complete; that remains the exact prefix join's contract.

Near-only connected components number 44,727 (including 967 nontrivial
components holding 3,041 documents; largest 54). No representative was
automatically deleted; membership in a near-component is not itself a
new direct similarity result. The separate common institutional author
group still connects every document for leakage controls.

## Automated global preparation

After an independently pinned native candidate catalog, the
`native_global_join.py` controller executes the actual global native exact
index merge, exact prefix capacity check, compact rare collision census,
bounded complete prefix join and native positive-edge verification, in
that order. It independently checks the sealed source/batch/body/index/
language roster and exact binary pins, and refuses caps, aliases, metadata
drift or incomplete profiles. On a calculated budget refusal it publishes a
blocked preparation receipt with the completed diagnostic steps, not an
admission. The caller must specify the per-step cumulative spool budget,
partition budget, disk reserve and timeout. It separately calculates peak
logical bytes and the cumulative worst-case compact join bytes from the
exact collision census before the join. A supervised per-job wall-clock
bound still belongs to the controller running the entire pipeline.

A new explicit native `filter-near-wide` operation uses the same exact
predicate with caller-bounded posting, pair and raw-body read caps. Legacy
`filter-near` limits are unchanged. The global driver rechecks every
positive pair without cross-source partitioning of the search and binds the
reassembled positive evidence to the exact original pair digest; it never
mints exposure roles. Synthetic CI exercises the complete actual native
chain, budget refusal, mutated catalog refusal and the >600,000-posting
wide filter with a real exact positive body pair. No source download or
model training occurs in CI.

### R10 opt-in exact length-window enumeration

The exact rare-first compact join now has a separate, explicit
`--compact-window-rare-first` profile. The existing compact and ordinary
modes retain their original theoretical 100,000,000 prefix-pair visit cap.
For the new profile the same pre-pair collision census is mandatory; the
100,000,000 bound instead applies to **actual length-compatible pair
occurrences**. The disk, partition, document, input/metadata and exact
intersection work limits are unchanged.

For each shared prefix, sort the document ordinals by (five-gram set
cardinality, ordinal). If `a <= b`, Jaccard 4/5 is impossible when
`5*a < 4*b`. As the right position increases, the lower compatible
position only moves right. Enumerate exactly the contiguous compatible
left interval, emitting canonical ordered ordinals, then retain the
existing external sort/dedup and independent exact intersection verifier.
Duplicate, zero-length and out-of-roster postings are refused. The
additional per-group vector is bounded by the existing one-million
document cap (two u32 values per entry, at most 8 MB).
The theoretical `prefix_visits` continues to mean the full unordered
shared-prefix count; new receipt fields distinguish
`enumerated_pair_visits`, `length_rejected_pair_visits`, and
`legacy_theoretical_visit_cap_fits`. Exact census/actual occurrence
agreement remains required. A dense length-homogeneous collision still
fails at the same actual occurrence cap.

The high-level native join exposes this only through an explicit
`--length-window-profile` option. It validates the new receipt fields
and still requires the source catalogue and independently rechecks
every positive. There is no automatic corpus admission, training,
capacity claim or threshold change for the ordinary profile.
A synthetic 14,160-posting group (20 disjoint length bands, 708 each)
has 100,245,720 theoretical pairs but only 5,005,560 emitted pairs; its
legacy profile refuses and the explicit profile's occurrence budget
fits. This is a bounded helper-level qualification, not an actual
Science corpus collision count, GPU result or input-cap expansion.
All new groups still require source-file rights, SEEN, independent
split/retention evidence and compatible training lineage.
