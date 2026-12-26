# Native multi-session observation identity V2

This is an opt-in extension of the host-pinned immutable cold snapshot reader.
It does not replace Claude's `--memory FILE` V1 live path or change existing
V1 snapshot bytes, readers, weights, response policy, clocks, or benchmark resets.

## Observed defects on main 3505393b73e5bffff7d995495eb7932f7ed4af25

* `remembered.rs::place` tests `link(ZERO, session, text)`: two independent
  observations with the same session and text are treated as the same delivery.
* V1 immutable snapshots reject repeated *batch* digests; an overlapping batch
  with different overall bytes can replay a previous individual observation.
  Their parent label is syntax-checked, not reconstructed from the file prefix.
* The host owns the authoritative current tip. An otherwise valid old history
  has to be rejected against its expected current tip, not against an
  unauthenticated digest that the file supplies itself.

## Native entry and format

```text
sml-tutor-a5 --memory-snapshot-build TENANT MAX_BYTES PARENT|- PARENT_PIN|- DELTA DELTA_PIN OUTPUT --event-ledger-v2
sml-tutor-a5 --a27-memory-query IMAGE PIN EPISODIC PIN SNAPSHOT PIN TENANT MAX_BYTES QUERY_FILE
```

All input and output files are private on Unix. The output directory must be
private and the output must not already exist. IDs are nonzero canonical
64-lowercase-hex digests supplied by the authorized host (not derived solely
from the observation's text). An event identifies the observation; a delivery
identifies the ingestion attempt. The private delta is a UTF-8 journal
containing only lines:

```text
O<TAB>DELIVERY_ID<TAB>EVENT_ID<TAB>M|D<TAB>KEY<TAB>DATED_ROLE_TEXT<LF>
```

The V2 file begins with the explicit V2 header and tenant. Every generation
has a boundary containing its complete predecessor SHA-256 and length (genesis
uses "-" and zero), then the incoming delta SHA-256 and length, followed by
exact incoming bytes. An existing parent is validated with its independently
provided pin, copied byte for byte, and only then extended. On a query, every
generation's prefix and actual batch hash/length are checked again before an
answer is emitted. The final complete-file digest is the expected host tip.

- Same delivery + same event + same payload is a retry, not an observation.
- Another delivery for the same event + identical payload is an alias, not
  another observation.
- Same delivery or event with a different binding/payload refuses.
- Different event IDs with identical payloads retain distinct observations.
- A retry-only generation is recorded in the lineage but does not change the
  observation projection, which follows first appearance order. The returned
  SHA changes because it includes the delivery ledger.
- Raw byte offsets remain valid; native M/D retrieval receives only the
  accepted original payload suffix. Q/N/R are never stored as observations.

This is not a signature, encryption, or authorization service. In particular,
a host that intentionally supplies an authenticated older tip can perform
explicit rollback; the reader refuses a truncated file against a newer
expected tip. A host must perform its own durable compare-and-swap of current
tip and external authorization for tenant/model/query. Concurrent children can
be prepared as separate exclusive files and are not an automatic promotion.
No erasure/tombstones, cross-tenant access, in-place mutation, learned memory,
or automatic conversion of V1 content are introduced. A V1 migration would
require original stable source event IDs.

## Qualification

The native CLI fixture compares the new path against V1 fed the event
projection, including a real retry, alias, genuine identical-payload events,
correction, both clocks, wrong tenant/parent/tail, conflicting IDs, no
overwrite, and rollback. This is contract evidence only. Independent real
document and true model pairing remains required before production admission.
The first implementation rereads and copies the full prefix. It is not a
claim of incremental time or storage complexity. A later host-owned
authenticated segment index must preserve the same event map and proof
coordinates before any incremental optimization.

**FR :** la V2 sépare identité de l'événement et de sa livraison, vérifie
chaque préfixe et lot, préserve les observations réellement distinctes et
ne déclare pas de nouvelle qualité du modèle. La tête courante et les droits
restent sous le contrôle explicite de l'hôte; la V1 n'est pas activée ou
modifiée implicitement.
