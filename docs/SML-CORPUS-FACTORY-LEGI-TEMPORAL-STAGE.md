# LEGI versioned candidate staging (R4 continuation)

Source-specific adapter for a pinned, bounded official DILA LEGI archive and
its independently pinned catalogue-pilot receipt. The previous ZIP/XML
Service-Public adapter has a different schema and must not be used. This is
candidate preparation only, not a document-level legal, rights or PII review.

## Temporal admission boundary

The adapter preserves article ID, parent text family, source member digest,
body digest, archive revision and validity interval in the private ledger.
For the isolated current-text profile the snapshot date comes from the exact
archive version. Only a record whose interval includes that date is eligible
for the candidate projection; the state label alone is insufficient. Future
and expired articles, ambiguous simultaneous versions of the same numbered
article, short bodies and contact-pattern candidates are excluded from this
projection, not deleted from the retained archive. This is a conservative data
staging rule, not an opinion on the actual effective law.

Candidate metadata retains the version interval and source family; all DILA
source candidates also share the DILA author group. The catalogue licence is
only a candidate label, not a licence/version attestation. Legal validity must
remain attached to the text at any later consumer. Do not mix this profile with
bilingual technical training or promote it to TRAIN without independent source
rights, PII and history/SEEN verification, group-aware splits and a date-aware
consumer. A regex contact rejection does not establish absence of personal data.

## Native path and observed qualification

`legi_versioned_stage.py ARCHIVE ARCHIVE_SHA PILOT_RECEIPT RECEIPT_SHA OUT`
produces a pinned candidate ledger and shard in a private new output directory.
`native_candidate_catalog.py` adds the isolated profile
`french-legi-versioned-pilot-v1`, binds all candidate bodies and temporal
metadata to the source ledger, and uses the existing real R0 projection,
Rust `sml-corpus-index` and native language check. The global catalog profile
and 100 GiB headroom gate remain intact; no broad global qualification or split
is implied by a per-batch test. Existing profiles are unchanged.

On one independently retained official versioned pilot, 34 article versions
from two parent families were observed. On the archive date, 30 were future,
one expired, one short, and two as-of candidates (2,136 normalized body bytes)
were staged. Real R0 → Rust index: two documents, twelve postings; native
French LID matched two of two; cold replay identical. Eight targeted Python
tests with genuine native index/LID binaries passed, including forged shard,
invalid source receipt, DTD/path, temporal overlap, wrong profile and replay.
No article content, private receipt, source pin from a private workflow, or
training weight is included in this repository. No admission, training or
claim that the source is a massive corpus. More sources require separate
versioned scope and rights/history evidence.
