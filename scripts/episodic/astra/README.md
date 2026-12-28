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

## B11. Quantity dependencies before calculation

Opt-in in the episodic reader via
`Conversation::ask_dependent_inventory`. Use
`characterization::dependencies::Model::select` for pre-calculation evidence alone.
The trained model sees original UTF-8 positions and local lexical/structural
features, not answer values. The lesson format is a passage and an ordered
list of [start, exclusive end, relation, optional action] for every occurrence.
The training stream is bounded at 1 MiB and 4,096 annotated observations.
The averaged multiclass perceptron learns direct counts, references, factors
and context. Predicate votes supply independent action proposals. Ambiguous
action votes have no sign. Scores are not probabilities.

A question seeds the search through matching count-noun lemmas directly
after numbers. A reference can use only a unique earlier explicit anchor.
A quantity per group can depend on the preceding group. Across sentences it
must also have a lexical bridge to that group. A reference shares relevance in
both directions while a group count is needed only from the child upwards.
Use surface, references, factors and both to ablate graph traversal after
the same fit and proposals. Missing or ambiguous bindings can leave the
selection unresolved. Numbers in the question are currently unsupported.
This path takes prose, not flattened numbered lists. Segmentation here
does not use a count of one or any other magnitude as a list marker.
The existing reader and earlier ASTRA routes keep their list handling.

These hypotheses are not a permission to rewrite the premise. The guard
recomputes the B5 decision and the graph from the same raw sources. It
vetoes unresolved selections and exclusions that intersect the newly needed
occurrences. A lack of veto is not a certificate. No bank or answer is read.

The separate stock entry point can calculate only after a closed independent
witness accepts the whole premise, the original question, all selected
positions, the signed action votes and the link to the original owner and
item. One named account, one literal opening stock and single-subject
anaphoric changes are assumed. In this controlled language every pronoun
refers to that unique owner. Non-inventory dependencies such as packaging
chains are proposals only. The existing typed IR and native ANF proof code
enforce the budget and nonnegative balances. Ordinary reads and stored
images are unchanged. Roll back by discontinuing the explicit new calls.

```bash
set -euo pipefail
cargo test --locked -p sml-tutor --test astra_dependencies
cargo test --locked -p sml-tutor --test episodic_memory dependent_inventory
cargo build --locked -p sml-tutor --bin sml-tutor-a5
bin="${CARGO_TARGET_DIR:-target}/debug/sml-tutor-a5"
d=scripts/episodic/astra
pin_input() { sha256sum "$1" | cut -d' ' -f1; }
args=("$d/dependencies.jsonl" "$(pin_input "$d/dependencies.jsonl")" "$d/dependency-demo.jsonl" "$(pin_input "$d/dependency-demo.jsonl")")
trace="$(mktemp)"
trap 'rm -f "$trace"' EXIT
for mode in surface references factors both; do
  "$bin" --numeric-dependencies "${args[@]}" "$mode" > "$trace"
  "$bin" --numeric-dependencies-replay "${args[@]}" "$mode" "$trace" "$(pin_input "$trace")"
done
"$bin" --numeric-dependencies-inventory "${args[@]}" both 4000000
"$bin" --numeric-dependencies-guard "${args[@]}" both "$d/necessity.jsonl" "$(pin_input "$d/necessity.jsonl")" joint
```

Append `-replay` to the inventory or guard command and add the trace path
and SHA-256 after its ordinary arguments to require exact replay. All three
commands reject unknown request fields. The demonstration and test fixtures
are development material. Keep experimental evaluation inputs, traces and
weights private. No automatic promotion.

## B12 · Count dependencies across passage and question

`Conversation::ask_unit_flow` requires the entire ordered premise.
`characterization::bridge::Model::select` proposes digit positions from both
original strings (half-open UTF-8 bytes). A target in the question can require
a factor in that same question, at any depth, or none of its numbers.
No answer, formula or magnitude is an input feature. The free-text branch
is an averaged binary perceptron over local cues, shared lemmas and target
agreement. Its training labels mark digit spans, with each side of a written
fraction counted separately. It does not resolve implicit quantities,
spelled numbers, or all numeric formats. A positive margin is a proposal,
never a mathematical claim. The other head learns unanimous cardinality
and rate votes for observed predicates. It proposes a backward path by
linking matching regular count nouns, including links across the two sources.

`Model::solve` requires a second, forward reconstruction from the original
document, without the learned weights. The witness only accepts a controlled
language of homogeneous, disjoint groups with no unmentioned contributors,
regular plural nouns, one definition per count and a single explicit
conditional fact before or after a count question. The per-group relation
can also be the condition. Units are literal count labels, not physical
measures. A witness certifies the conditional total under these assumptions,
not their truth in the world. The whole forest must be well defined. A
cycle, even outside the queried branch, invalidates the proof. Only a
verified path of two or more positions can run native Truth2 products.
Each step is checked against the existing independent decimal oracle.
An exhausted budget can leave a partial trace but no answer.

All modes compute the same local observations and candidate path. The
`all` and `local` controls suppress the path and cannot execute.
`units` uses that path or retains all digits, `both` uses the path
or falls back to local proposals. Only the path licenses a witness check
that can succeed. No ordinary command or stored image is changed.
Use the ordinary interface to roll back. Never project these masks onto
a deployed reader or admit weights from an experiment automatically.

```bash
set -euo pipefail
cargo test --locked -p sml-tutor --test astra_bridge --test episodic_memory
cargo build --locked -p sml-tutor --bin sml-tutor-a5
bin="${CARGO_TARGET_DIR:-target}/debug/sml-tutor-a5"
d=scripts/episodic/astra
pin_input() { sha256sum "$1" | cut -d' ' -f1; }
args=("$d/bridges.jsonl" "$(pin_input "$d/bridges.jsonl")" "$d/bridge-demo.jsonl" "$(pin_input "$d/bridge-demo.jsonl")")
trace="$(mktemp)"
trap 'rm -f "$trace"' EXIT
for mode in all local units both; do
  "$bin" --numeric-bridge "${args[@]}" "$mode" 4000000 > "$trace"
  "$bin" --numeric-bridge-replay "${args[@]}" "$mode" 4000000 "$trace" "$(pin_input "$trace")"
done
cat "$trace"
```

The public demonstration contains both refusals and verifiable examples.
Private measurements, learned weights and historical data stay outside Git.

### Retaining previous selections

A single matching noun without an actual dependency cannot displace
the ordinary position proposal. To extend B11, pass its pinned lesson
set to `Model::extend` or the explicit CLI below. A B11 selection is
retained verbatim, including an abstention during its verification or
execution. B12 is consulted only after a selection refusal. Its output
retains that refusal and distinguishes proposals from verified answers.
The two solvers can never each spend the same gate allowance.

```bash
# With the shell variables and pin_input from B12 above
"$bin" --numeric-bridge-extend "${args[@]}" both 4000000 "$d/dependencies.jsonl" "$(pin_input "$d/dependencies.jsonl")"
```

## B13 · audit value necessity without arithmetic

`Conversation::audit_unit_flow` and `characterization::bridge::Model::audit`
use B12's selection from the immutable document and its independent forward
witness. A certificate describes an exact mathematical product over
independently variable natural-number slots. Units, relations, target and
all other structure stay fixed. It makes no claim that an answer fits a
circuit or that an entire sentence can be deleted. No product, answer,
execution permission or gate expenditure is part of this diagnostic.

The path records structural dependencies. A value support fixes enough
of those slots to determine the product for every completion of the
others. Without any observed zero, the only minimal support is the path,
including factors equal to one. With zeros, each path zero is a singleton
support. Any set lacking a fixed zero and missing a factor admits both a
positive and a zero completion. The indispensable indices are the
intersection of all minimal supports. Two zeros yield an empty intersection
even though the empty set is insufficient. Off-path zeros never count.

`strict` uses all B12 checks. Diagnostic `isolate` also permits an absent
predicate vote outside the independently confirmed target path when the
whole clause is structurally verified. The grammar must recognize it.
The verifier still checks the original numbers, sources, all definitions,
cycles, malformed literals and conflicts, including conflicting learned
votes. The isolated indices remain visible. Neither policy changes the
solver. Missing on-path votes and local-only proposals cannot certify.

Run the paired test and exact replay from the workspace root.

```bash
set -euo pipefail
cargo test --locked -p sml-tutor --test astra_necessity_audit --test episodic_memory
cargo build --locked -p sml-tutor --bin sml-tutor-a5
bin="${CARGO_TARGET_DIR:-target}/debug/sml-tutor-a5"
d=scripts/episodic/astra
pin_input() { sha256sum "$1" | cut -d' ' -f1; }
args=("$d/bridges.jsonl" "$(pin_input "$d/bridges.jsonl")" "$d/bridge-demo.jsonl" "$(pin_input "$d/bridge-demo.jsonl")")
trace="$(mktemp)"
trap 'rm -f "$trace"' EXIT
for policy in strict isolate; do
  "$bin" --numeric-bridge-audit "${args[@]}" both "$policy" > "$trace"
  "$bin" --numeric-bridge-audit-replay "${args[@]}" both "$policy" "$trace" "$(pin_input "$trace")"
done
```

Keep using the previous calls to opt out. No snapshot or lesson update
is needed. No ordinary answers or training weights change.

## B14 · Temporal transfer projection (opt-in)

`characterization::Model::transfer_plan` projects subject-oriented roles from
the existing inventory lessons. The question selects one account or the
joint stock of two, initially, after a one-based movement rank in document
order (all items), or now. Each account needs exactly one observation of
its own item, at opening or closing. Each transfer has a named sender and
recipient. No intermediate stock citations, coreference or inferred units.
The same closed inventory vocabulary and source limits apply, with one
canonical unsigned integer of at most 18 digits per sentence and up to 128
sentences. Accounts without observations outside the target can start at any
sufficiently large nonnegative balance. A second observation on an account
is out of scope. Use complete chronological documents only.

The proposal uses occurrence positions, order and learned predicates before
amount arithmetic. A forward account contributes a prefix and an inverse
one a reversed suffix. Only opposing contributions to the **same occurrence**
cancel. The independent grammar and ledger walk veto any disagreement in
either path, even if the group total would be unaffected. Then all observed
accounts must remain solvent, including outside the query interval.

`Model::transfers` reports the checked algebraic support, cancelled and
outside rows. Within support, an indispensable amount admits a change
by one in at least one direction with all other readings fixed. A locked
amount admits neither. This test concerns nonnegative integer histories,
independently of implementation limits. It does not remove locked operands
from the proof or infer a minimal jointly sufficient set. For the answer,
the typed graph uses positive terms before debits, checks each native ANF
operation and compares against separate chronological reconstruction.
Direct observations require zero arithmetic. Budget failure never returns
a scalar fallback. Span offsets are half-open UTF-8 bytes.

`Conversation::ask_transfers` requires the entire premise. For the CLI,
`surface` traverses the full changes and keeps the first nonzero contribution
per movement. `time` restricts traversal to the requested instant, `group`
sums contributions, and `both` enables both mechanisms. All four policies
use the same downstream checks and gate allowance.

```bash
cargo test --locked -p sml-tutor --test astra_transfers --test episodic_memory
cargo build --locked -p sml-tutor --bin sml-tutor-a5
bin="${CARGO_TARGET_DIR:-target}/debug/sml-tutor-a5"
pin_input() { sha256sum "$1" | cut -d' ' -f1; }
train=scripts/episodic/astra/inventory.jsonl
work=$(mktemp -d)
docs="$work/docs.jsonl"
trace="$work/trace.jsonl"
echo '{"question":"How many stamps did Lena and Sam have after transfer 1?","passage":"Lena had 6 stamps. Sam had 2 stamps. Sam received 3 stamps from Lena. Sam gave 2 stamps to Clare."}' >"$docs"
opts=("$train" "$(pin_input "$train")" "$docs" "$(pin_input "$docs")" 4000000)
"$bin" --numeric-characterize "${opts[@]}" learned
for policy in surface time group both; do
    "$bin" --numeric-transfers "${opts[@]}" "$policy" >"$trace"
    "$bin" --numeric-transfers-replay "${opts[@]}" "$policy" "$trace" "$(pin_input "$trace")"
done
```

Disable by omitting the new opt-in calls. No ordinary route, trained image,
bank or memory format changes. Constructed checks give no admission on
unrestricted text.

## B15 · Linked counts in free text

The opt-in second reading is available through
`characterization::comparison::Model::{fit,plan,read}` and
`Conversation::ask_comparison` for a complete premise. For paired use call
`PlanBank::predict_comparison` with the original selector and bank.
Its `value` is the proposed output. `changed` indicates a replacement.
On a veto or equal value retain the original value, program and citations
under `baseline`. On a change the evidence is the checked `comparison`
object. Its proposal alone is never permission to replace a value.
Ordinary CLI calls and all historical bank bytes stay unchanged.

The small supervised model projects a masked clause onto a relation
cue and number form, retaining possible roles per context. No magnitude,
name, target value or document ID is a key. The 14 original examples in
`comparisons.jsonl` label relation types only. Absent or contradictory
votes veto the reading. The English grammar, entity links, time checks,
implicit units, target resolution and arithmetic checks are deterministic.
Use comparable stocks or activities, one item type, named participants
and one anchor per connected component. An unambiguous pronoun, a relative
clause or a fact supplied in the question can contribute an edge. A stated
group size checks coverage and is never an operand. The scope excludes
arbitrary coreference, unseen syntax, changes over multiple periods and
ambiguous comparisons. Unqualified group totals assume all the named
accounts are intended. A shortened head may inherit the unique fully
specified noun of the anchor and question.

Each accepted plan lists source spans in UTF-8 bytes, directed paths,
and required row indices before value arithmetic. A separate witness checks
the surface directions, original amounts against the shared scanner,
targets, domain and solvability of every component. It propagates from
known values, including branches outside the requested path. The reduced
program shares common prefixes. Original spans live in the plan. The
typed IR hash covers a normalized component tape, with each input linked
to an original row. Each native sum, product, subtraction and exact
division must match its IR intermediate. Division uses repeated native
subtraction with borrow-directed shift wiring. CPU control and source
checks do not count as ANF gates. On budget exhaustion, the comparison
returns no answer, even when the reference evaluation has succeeded.

- `off` retains the ordinary prediction.
- `local` requires the immediately preceding account as the reference.
- `forward` resolves named references anywhere in the story.
- `both` also traverses inverse relations.

All modes receive the same original document. The gate ceiling applies to
the new reading only. A replay recomputes both readings and compares the
entire pinned output. Example with an existing private selector and bank
in the environment variables `OPS` and `BANK` follows.

```bash
cargo test --locked -p sml-tutor --test astra_comparison --test episodic_memory
cargo build --locked -p sml-tutor --bin sml-tutor-a5
bin="${CARGO_TARGET_DIR:-target}/debug/sml-tutor-a5"
pin_input() { sha256sum "$1" | cut -d' ' -f1; }
train=scripts/episodic/astra/comparisons.jsonl
work=$(mktemp -d)
docs="$work/docs.jsonl"
trace="$work/trace.jsonl"
echo '{"question":"If Jia has 42 postcards, how many postcards do they have altogether?","passage":"Nils has 4 fewer postcards than Rae. Jia has twice as many postcards as Nils."}' >"$docs"
opts=("$train" "$(pin_input "$train")" "$docs" "$(pin_input "$docs")" "$OPS" "$(pin_input "$OPS")" "$BANK" "$(pin_input "$BANK")" 4000000)
for mode in off local forward both; do
    "$bin" --numeric-comparisons "${opts[@]}" "$mode" >"$trace"
    "$bin" --numeric-comparisons-replay "${opts[@]}" "$mode" "$trace" "$(pin_input "$trace")"
done
```

Rollback is to select `off` or resume ordinary `PlanBank::predict` calls.
No admission, bank migration or production publication is requested here.

### Grounded groups and rates (ASTRA B16, opt-in)

Use `comparison::binding::Model::fit` with the comparison clauses and the
separate marker lessons in `bindings.jsonl`. A lesson labels a single word.
The votes can veto a role, including when labels disagree. The equation
families and their grammar are explicit Rust rules. Neither file carries
a benchmark index, a target answer or an executable formula.

`PlanBank::predict_bound` keeps the full comparison reading in `prior`.
`Conversation::ask_bound` exposes the two decisions on a complete temporary
premise. After an unresolved comparison, `people` adds coordinated lists
and single kin references, and `pairs` allows homogeneous count ratios
anchored and requested in pairs. These paths reuse the comparison lessons.
`total` looks for two constrained stocks or an explicit equal division.
`rate` binds group size, price or interval to a matching output and time
window. The last two paths use the additional marker votes. The reader
retains source offsets, checks units and whole counts, and verifies a
separate arithmetic witness against the native result. Fixed time and
calendar units belong to separate families. Unknown wording, inconsistent
units, partial cycles and insufficient gates yield no new answer.

Only one native tape can run across the two specialists. The ceiling
covers native gates, excluding the ordinary bank, parsing, witnesses,
serialization and replay. A prior proof attempt or hard arithmetic refusal
blocks the extension. Generalization beyond the supported English forms
is unmeasured. To roll back, use `prior` or the previous comparison API.
Existing bank images and default entry points stay unchanged.

With private `OPS` and `BANK` paths as in the comparison example, run

```bash
cargo test --locked -p sml-tutor --test astra_bindings --test episodic_memory
cargo build --locked -p sml-tutor --bin sml-tutor-a5
bin="${CARGO_TARGET_DIR:-target}/debug/sml-tutor-a5"
train=scripts/episodic/astra/comparisons.jsonl
roles=scripts/episodic/astra/bindings.jsonl
work=$(mktemp -d)
docs="$work/docs.jsonl"
echo '{"question":"How many pages does Emi print in 3 hours?","passage":"Emi prints 5 pages every 15 minutes."}' >"$docs"
opts=()
for f in "$train" "$roles" "$docs" "$OPS" "$BANK"; do
    opts+=("$f" "$(sha256sum "$f" | cut -d' ' -f1)")
done
for mode in prior people pairs total rate all; do
    trace="$work/$mode.jsonl"
    "$bin" --numeric-bindings "${opts[@]}" 4000000 "$mode" >"$trace"
    "$bin" --numeric-bindings-replay "${opts[@]}" 4000000 "$mode" "$trace" "$(sha256sum "$trace" | cut -d' ' -f1)"
done
```
