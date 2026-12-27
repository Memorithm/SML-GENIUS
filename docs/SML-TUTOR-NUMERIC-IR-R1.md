# Numeric IR R1 — parallel shadow and explicit backend capability

Status: first migration candidate, not promotion. Baseline `d0e5631a16e17c968c3b4090d86dc656b210662b` (#1400). Ordinary inference, lesson images, existing native arithmetic route and bank retention gates stay unchanged. No new dependency, model weights, downloaded data or GPU work.

## Contract

- `NumericIrGraph` is an ordered, bounded DAG, with node IDs equal to positions. Every dependency must precede its consumer; all nodes must be reachable from the root. Cycles, forward references, missing nodes, unused nodes and invalid UTF-8 byte spans are rejected before evaluation.
- Source occurrences are tied to the exact question or passage. Typed literal values are parsed by the existing exact rational implementation; known units use the existing unit table, adjacent to the number. Counts with different explicit object tags remain different dimensions. Owner/object spans and total-supply/per-item-capacity roles are carried from the caller. **The IR does not itself solve linguistic role attribution**; it validates the declared representation. The old selector is explicitly `LegacyUnsigned` with unbound semantics, not an independently proven typed interpretation.
- Dimensions are checked across the entire graph before arithmetic. Addition/subtraction/gap requires equal dimensions; multiplication/division composes dimensions; full capacity requires same known length/mass/volume dimension and declared total and per-item roles in that order. No magnitude swap. Calendar months/years are not fixed length days; currencies do not implicitly convert. Volume and cubic length are intentionally not unified in R1 (fail closed).
- Reuse reduced bounded rational arithmetic instead of creating an alternate arithmetic engine. Reference results are in existing base units (e.g. metres, seconds, grams, millilitres); output unit selection/conversion and calendar/date interpretation remain later passes.
- Native lowering is admitted for a single identity or binary sum / absolute gap over normalized exact unsigned integer operands ≤999,999. Unit normalization is CPU reference arithmetic, not ANF. Unsupported fractions, multiply/divide, calendar, multi-step native graph and unsupported shapes return an explicit refusal. The native result is compared to the exact reference; no hidden scalar substitution. READ has no ANF receipt. GPU not invoked.
- Canonical bytes include version, exact input strings (not normalized text), profile, locale, nodes, spans, roles and ordered dependencies, with fixed tags and little-endian lengths. Identical ordered IR and input produces identical bytes; this is not a graph-isomorphism canonicalizer. Audit includes digest of graph and a second digest binding result and declared backend. No gold/label enters prediction, no raw source output by the existing CLI.
- R1 leaves `Selector::predict_anf` intact and exposes opt-in `predict_anf_ir` on the same selected legacy program. Both paths use the same frozen selector and evidence. The IR stores exact token byte spans; typed callers can directly construct a graph and call the executor. This is a shadow API, not an automatic switch. The optional CLI `--numeric-read-ir OPS PIN JOURNAL PIN [--checked-numbers]` uses the real pinned journal, preserves stdout outside timing, and emits only graph/result digests, selected backend and explicit semantic-binding=false on stderr. Existing `--numeric-read-anf` remains unchanged.

## Qualification contract

Local isolated Rust 1.89.0 tests use the exact merged `number.rs` and `units.rs` and original R1 self-tests. Seven targeted cases cover rational rate, incompatible dimensions, detached units, count/currency/calendar domain differences, malformed DAG, refusal/divide-by-zero, capacity role asymmetry, deterministic encoding and typed integer normalization. These are unit-level contracts, not actual language learning or speed claims.

New integration test `numeric_ir` compares legacy native ON vs opt-in IR on the same 95 extended TSV rows and 29 skills TSV rows, four frozen-selector combinations (V1 / V2, normal / checked), 496 total paired rows. Require 100% matching answer/operator/evidence and native receipt, deterministic audit digest and unchanged selector image; report native/identity/refusal counts. This checks **legacy shadow parity, not accuracy of extended/skills answers**. Existing `numeric_extended`, `numeric_skills`, `numeric_anf_cli` and ordinary workspace CI remain required and unchanged. Separate typed sum test verifies actual native receipt and unsupported division refusal. Native full integration requires exact-head CI; local isolated tests do not establish it.

### Actual R1 shadow result (2026-12-27)

Rust 1.89.0, exact baseline and candidate, CPU cloud, two build workers, dev debug information disabled and incremental compilation off. The unmodified old route and opt-in route compare same selector, same journal, output apart from timing, and native receipt in the integration test. The actual CLI digest and typed native test passed.

| Panel | Paired decisions | Identical | ANF operations | Identity reads | Abstentions |
|---|---:|---:|---:|---:|---:|
| 124 targeted TSV × 4 selector policies | 496 | 496 | 340 | 88 | 68 |
| GSM8K TRAIN-derived DEV, actual problems | 1,422 | 1,422 | 117 | 1,193 | 112 |

Real panel uses a previously frozen private preparation: 8,512 templated lessons from 877 admitted families, DEV 1,422 real rows, identical selector and journal. Both variants gave exactly **26 correct, 1,284 wrong, 112 abstentions**. One process wall time 0.169s old and 0.397s IR (including I/O on shared cloud, not a latency or throughput qualification). This is a migration parity result, not improved understanding, independent test or the extended bank. No official TEST opened or weights promoted. Historical overlap unknown. The source documents, private selector and exact private receipts are retained separately and are not published.

Mandatory local gates completed on Rust 1.89.0: `cargo fmt --all -- --check`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, and `cargo test --locked --workspace` (4,056 passed, zero failed, 22 ignored across the workspace, including doctests). Local runtime qualification is distinct from exact-head repository CI.

Only after independent typed binding is integrated and the full extended/skills TSVs are translated with semantic coverage, check parity per operator, graph and evidence; unsupported rows must be counted, not hidden. Then compare a frozen real-document family panel with answerable and unanswerable cases, reporting correct/wrong/refusal paired transitions against both historical default and retained bank. No pruning of old paths before those gates. Current 191/1422 experimental bank score is a baseline, not a result of R1.

## Planned next stages

1. **R1 follow-up:** extract actual `text/quantity/calendar/relations` facts once from source with roles and exact spans; build typed DAGs, replace magnitude and unbound object heuristics with explicit constraints. Add output conversion, compound durations, object-bound ownership relations, and independently proved native lowering for additional operations (not scalar fallback). Full typed TSV coverage is required before switching an existing path.
2. **R2 TUI:** dedicated optional binary and feature, keyboard-only single window (minimum 120×36; safe resize) with source spans, typed DAG, verified native trace + independent oracle, bounded event frames and deterministic replay. Show "reference only / native CPU / physical GPU proven / not run" separately. No GPU execution by default; GPU-diff only under explicit profile and physical qualification.
3. **R3 cleanup:** after parity, real-document tests and coverage, replace duplicated extraction with passes and retire silent fallback paths, one reversible migration with explicit old checkpoint. Do not remove any route merely because the new graph exists.

## Résumé français

Ce premier lot impose un graphe typé et un chemin parallèle, sans modifier le lecteur existant. Le calcul rationnel exact reste l’oracle ; seuls les calculs compatibles avec le moteur ANF actuel reçoivent une preuve native. Les rôles linguistiques restent à connecter aux extracteurs. La future TUI doit afficher les preuves, les refus et les limites, pas seulement les résultats.
