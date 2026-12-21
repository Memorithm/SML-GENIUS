# Resident checkpoint weight audit

The `sml-weight-audit` binary connects two pinned resident-trainer checkpoints to a read-only weight comparison. It is not a training, promotion, or model-quality command.

```text
sml-weight-audit PARENT_DIRECTORY PARENT_MANIFEST_SHA256 CHILD_DIRECTORY CHILD_MANIFEST_SHA256 A B HEAD
```

Use the parent and child manifest pins recorded by the admitted run, not pins supplied by the files being examined. The tool verifies content identity, compatible layouts and monotonic accounting; it cannot establish genealogy by itself. A/B are decimal context bytes; HEAD is the factorization-specific output head (independent bits: 0–7; MSB tree: 1–255). Use canonical absolute directories and frozen inputs. The bound is 48,829 pages per checkpoint; the scan streams payloads and verifies the hashes of the bytes it actually consumes.

- **Global:** count all numeric changes, affected pages, new training touches, and changes to previously touched weights. The tool rejects a reset touch bit, a change in a never-touched weight, malformed accounting and bad pins. Positive and negative zero count as the same numeric weight, but content hashes still distinguish them.
- **Selected route:** for each of the 17 active features, report the actual page slot, its touch/change status, and whether individually zeroing the child coefficient changes the selected output-head probability. Collisions may make a slot relevant to more than one context. A touch need not change a value, and an individual zeroing effect need not change the selected bit, byte, or task outcome.
- **Disclosure:** pin and address metadata are output, not raw coefficients or probabilities. Keep per-route receipts on the authorized host; report only approved aggregates externally.

The tests compare each ablation to the ordinary scoring path on a distinct, edited synthetic copy. This verifies the verifier; it does not mean a privately retained production checkpoint was inspected. Frozen TEST performance and f32/Q4 transfer require their own evaluation receipts.

## Français

L’outil lit deux sauvegardes épinglées sans les modifier. Il sépare les poids changés, les poids touchés et l’effet local de la mise à zéro d’un poids, pour l’une des routes choisies. Il ne prouve ni la parenté des sauvegardes sans le reçu d’exécution, ni un gain fonctionnel sur des tâches inédites.
