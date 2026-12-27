# ASTRA inventory research contract v1

The SML-GENIUS destination is `sml_tutor::episodic::engine::Conversation::ask_inventory` over a complete premise, with an explicit training image, mode and gate allowance. It declines lasting memory and overlong conversations. The batch equivalent uses the same `ir::characterization::Model::read`. Existing reader and bank defaults stay untouched. There is no automatic admission, no GPU dispatch and no new dependency.

## Reproduce from the repository root

The fixtures here are original constructed contract checks. The 32 training lines contain 108 gold edge labels and one formalism per document. No final numerical answer is supplied to fitting or inference. These checks are unsuitable for evaluation of general text understanding.

```bash
set -euo pipefail
cargo test --locked -p sml-tutor --test astra_inventory --test scope_missing_quantity
cargo test --locked -p sml-tutor --lib characterization
cargo test --locked -p sml-tutor --test episodic_memory inventory_requires
cargo build --locked -p sml-tutor --bin sml-tutor-a5
bin="${CARGO_TARGET_DIR:-target}/debug/sml-tutor-a5"
data=scripts/episodic/astra
train="$data/inventory.jsonl"
docs="$data/documents.jsonl"
pin_input() { sha256sum "$1" | cut -d' ' -f1; }
args=("$train" "$(pin_input "$train")" "$docs" "$(pin_input "$docs")" 4000000)
for mode in off lexical structure fixed learned; do
  "$bin" --numeric-characterize-brief "${args[@]}" "$mode"
done
trace="$(mktemp)"
trap 'rm -f "$trace"' EXIT
"$bin" --numeric-characterize "${args[@]}" learned > "$trace"
"$bin" --numeric-characterize-replay "${args[@]}" learned "$trace" "$(pin_input "$trace")"
```

The learned example emits 24, 10 and a refusal. Retain the source revision, exact lesson bytes, document bytes and ordered JSON lines for replay. A pin authenticates byte identity only when compared with a trusted reference. Trace data contain values, offsets and digests. Keep private traces in the approved evidence store. Profiling adds per-request nanoseconds to stderr. Compile and native intervals are parts of prove. Brief mode omits trace serialization but still checks every proof.

## What is learned

The two nonparametric classifiers store distinct labeled projections. Edge completion compares subject and counterparty alignment, item identity, presence of a second participant and the local predicate and connector. It uses no numerical value, name, item string, occurrence ID, passage embedding or target answer as a key. Formalism completion uses just five incidence bits about endpoints in the filtered graph. It chooses forward composition, inverse solution of a single linear conservation equation, or unsupported. Training projects annotated edges. Prediction reconstructs edges from observations without annotations. Equal minimum Hamming distances across classes cause refusal. Distances are ordinal and uncalibrated. Poisoned role and form labels test whether both predictors actually change the proposed computation.

Off returns observations alone. Lexical removes all four links, structure removes both word features. Fixed computes the same rankings and forces the forward policy. All active modes share the same gate allowance. Refusals can end early. Smaller actual work does not establish a matched-latency comparison.

## What is checked

A separate checker reads the raw question and all clauses with a deliberately closed bilingual grammar. The grammar bounds the proof domain. It cannot provide missing proposals, authorize a model tie or repair the model. It compares exact byte spans, selected endpoint, owner, item and direction, including the other side of a transfer. The domain assumes distinct explicit names, homogeneous count nouns with stable spelling, integer counts and a complete chronological list of transfers. One observed endpoint and at least one movement are required. No implicit coreference, unlisted units, estimates or general discourse are certified. The lexicon for count nouns cannot rule out every possible unit or ambiguous proper name. Interpret receipts only under these domain assumptions.

The planner regresses the requested stock by one transfer per subgoal. Inverse synthesis undoes events in reverse order. A separate walk checks leaf identity, order, signs and dependencies. Numeric IR v1 checks the typed graph and provides the independent exact reference. Intermediate stocks must be nonnegative and at most 10^18. Each binary result comes from a native ripple ANF integer program with operand-dependent width. Both Truth2 and Wide nodes consume budget. No inference falls back to the oracle. Partial receipts after exhaustion are not answers. This experiment neither extends the native wide arithmetic limit nor learns arithmetic gates.

The batch route keeps existing IR bounds of 2,048 question bytes and 16,384 passage bytes and the shared scanner limit of 48 quantities per clause. Each document permits at most 256 observations. The bound of 256 IR nodes accommodates 128 selected counts, including the anchor. Unparsed numerical tokens preclude execution. Conversation inherits the tighter complete-premise bound. Keep historical bank bytes for rollback. To disable, stop calling this opt-in route. The separate scoped purchase change checks remainder consistency for explicit amounts when quantity is missing, never returns an inferred quantity and can be reverted independently.

## Independent diagnostic on the frozen plan reader

The shadow example uses the existing Reader and PlanBank images directly. It runs the frozen reader twice per query, first unchanged and then with at most one outer sentence removed. Both outputs include citations mapped to original byte offsets. No shadow value is an admitted reply or a semantic proof.

```bash
cargo test --locked -p sml-tutor --example astra_scope_probe
cargo build --locked -p sml-tutor --example astra_scope_probe
```

The example accepts nine positional arguments. Use the existing selector file and its SHA-256, plan bank and SHA-256, role labels and SHA-256, input JSONL and SHA-256, then a mode. Each training row has only a string sentence and a Boolean metadata field, with exactly one token containing digits. Include both classes. Requests have only question and passage strings. The training order and eight passes determine a sparse integer averaged perceptron. No numeric answer, imported model or evaluation annotation enters inference. Labels and evaluation documents stay private.

Off keeps the original text. Shape uses clause geometry, words uses lexical features with numerical tokens masked, joint combines both and linked also vetoes removal on question overlap. Only the two ends are probed, with no removal when both are proposed. A positive score does not establish that a sentence is irrelevant. Measure harm on necessary facts and intact documents as well as recoveries on independently perturbed copies. Each output row includes both readings and the image and input identities. Timings on stderr cover preparation and both calls before serialization. No GPU or ANF execution is implied by a plan trace.

## ASTRA B5 · prerequisite selection

Base revision `9ff14e878015b4eb1f1b614b77eb2ef064d0b234`. The opt-in model entry point is `Conversation::ask_needed_inventory`. The batch equivalent is `ir::characterization::necessity::Selector::inventory`. `Selector::select` returns the occurrence mask alone, before any program search, balance check or ANF gate. Numeric tokenization and unit normalization still run. The ordinary reader and existing inventory mode retain their previous defaults.

`necessity.jsonl` contains 25 distinct projections of applicable inventory lessons and 49 additional original scenarios, including different questions on a shared text. Each label is a source, UTF-8 start, exclusive end and Boolean operand-membership target. Observations must match the complete ordered scan, passage then question. Duplicate pairs, misaligned labels, unknown fields and incomplete parses fail. No numeric answer, imported model or evaluation annotation is needed.

The learner fits binary membership, using twelve ordered passes of an averaged integer perceptron with 22 flags, their distinct pairwise products and a bias. For each example a nonpositive signed margin adds the signed active terms to the weights. The inference vector is the sum of all post-step weight vectors. The margin is uncalibrated. A zero score or empty selection stops the active route. The feature bit order is defined in `characterization/necessity.rs`. Local flags describe source, unit, ratio, percent, spelling, neighboring occurrences, boundaries and possible subject. Relations measure endpoint and local lemma alignment, repetition and participant structure. They are hypotheses, including for pronouns or multiple clauses. No raw vocabulary, position, entity ID or magnitude is a model parameter. A value change that changes tokenization is outside the invariance contract.

All four policies extract the same features. Local uses the first ten flags, links the other twelve, joint both groups and their interactions. All scores with the full basis but forces all quantities on and bypasses filtering for the inventory control. The basis has 254 slots, active update counts can differ. The image identity covers schema, policy and the ordered little-endian i64 vector. Also retain the code, training and source digests. Source limits follow inventory. Training allows up to 1 MiB and 8,192 labels.

The mask may resolve only a tie among equally ranked edge roles. It never overrules a unique role or selects the direction of a transfer on its own. A disagreement, missing role or surviving tie fails closed. Inspect the mask, the original edge votes and the independently verified sources separately. The source verifier still sees every clause, including excluded accounts, and can reject a physically inconsistent balance. A rejected or irrelevant fact is not permission to delete the supporting text. Reconstruct the verified answer only from the proof. To roll back, stop requesting the new entry point. No persistent state or bank format changes.

```bash
set -euo pipefail
cargo test --locked -p sml-tutor --test astra_necessity
cargo test --locked -p sml-tutor --test episodic_memory needed_inventory
cargo build --locked -p sml-tutor --bin sml-tutor-a5
bin="${CARGO_TARGET_DIR:-target}/debug/sml-tutor-a5"
d=scripts/episodic/astra
pin_input() { sha256sum "$1" | cut -d' ' -f1; }
args=("$d/necessity.jsonl" "$(pin_input "$d/necessity.jsonl")" "$d/documents.jsonl" "$(pin_input "$d/documents.jsonl")")
trace="$(mktemp)"
trap 'rm -f "$trace"' EXIT
"$bin" --numeric-necessity "${args[@]}" joint > "$trace"
"$bin" --numeric-necessity-replay "${args[@]}" joint "$trace" "$(pin_input "$trace")"
for mode in all local links joint; do
  "$bin" --numeric-necessity-inventory "${args[@]}" "$mode" "$d/inventory.jsonl" "$(pin_input "$d/inventory.jsonl")" 4000000
done
```

For private paired evaluation only, `--numeric-necessity-shadow` takes the same four input arguments and policy followed by selector, selector pin, bank and bank pin. It chooses the mask before either V5 prediction. Two predictions per question compare the original with a same-byte-length copy that blanks excluded passage magnitudes. No question is edited. Unresolved selection, exclusion in the question or an empty projected passage leaves the text unchanged. Offsets survive, token and sentence boundaries need not. Neither prediction is a semantic certificate or a service response. Internal timings on stderr are fitting nanoseconds, then per query selection plus projection, original evaluation, second evaluation, and total through JSON serialization excluding writes. Keep private receipts out of commits.
