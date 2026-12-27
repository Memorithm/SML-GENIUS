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
