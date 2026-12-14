# SML-TUTOR R8j — affine disagreement probes

Use `Notebook::study_discriminating` for explicit keyed lessons.
The original study and automatic observation paths are unchanged.

All twelve missed lessons on the original R8i stream were refuted at
the exam without entering adaptive selection. The old challenge checks
possible leaf outputs but does not solve the affine equations. After
the normal challenges, rebuild these equations on surviving assignments
using the transcript. A collision between leaf outputs adds no constraint.
Ask only where a surviving affine hypothesis can disagree with the
nominee. A contradiction opens adaptive selection before the single
independent exam. No exam feedback is used.

Scan at most 4,096 candidate coordinates and request at most 16 extra
challenge labels within the existing 192-label total. Exclude prior
queries, TRAIN and DEV. Downstream adaptive selection can also consume
labels. This is a bounded search and can miss disagreements.

## Reproduce

```sh
cargo test --locked -p sml-core --lib triple_streams_seeded -- --nocapture
cargo test --locked -p sml-core --lib affine_probe_transcript
```

Each variant starts with a fresh notebook per seed and receives the
same three targets in order. The first 16 seeds informed development.
Seeds 17–80 use the same generator and bank with fixed probe parameters.

| Seeds | Path | Admitted | Compacted triples | Total labels | Peak |
| --- | --- | ---: | ---: | ---: | ---: |
| 1–16 | R8i | 36/48 | 7 | 2849 | 100 |
| 1–16 | R8j | 48/48 | 16 | 3045 | 102 |
| 17–80 | R8i | 151/192 | 29 | 12297 | 192 |
| 17–80 | R8j | 188/192 | 60 | 13001 | 192 |

Each admitted revision matched all 65,536 outputs after compaction and
binary restore. The denominator for retention excludes refused lessons.
These results concern synthetic parity with deliberate leaf collisions.

The four remaining R8j misses were Unresolved at 192 prefix labels
without expansion. They occurred for seeds 36, 68 and 75 at operation
2 with mask 27, and seed 71 at operation 3 with mask 23.
