# QWL-DBM-04F — bounded incremental signed-plane inference

Use one `PlaneSession<B>` per sequence in a software experiment. B is 2,
4, 6 or 8, including the sign bit. The caller chooses the precision and
whether to apply the correction once at construction. An episode ID is
an application identifier. It cannot prove the identity of a sequence.

```rust
use sml_qwl07::boolean::dense_memory::{calibrated::planes::stream::PlaneSession, WIDTH};
let mut state = PlaneSession::<4>::new(42, true).unwrap();
let first = state.push(42, 0, &[0.0; WIDTH]).unwrap();
assert_eq!(first.weights, vec![1.0]);
let _proposal = state.push(42, 1, &[1.0; WIDTH]).unwrap();
state.rewind(42, 1).unwrap();
let _replacement = state.push(42, 1, &[-1.0; WIDTH]).unwrap();
```

Pass the original activation row of width 2,048 at the next zero-based
position. Consume the returned output once. Feeding the corrected row
back into this same session would change its semantics. The caller may
reuse the input buffer after each successful push. Invalid rows,
sequence IDs and positions return an error before any state change.
After 64 tokens, pushes fail until a rewind or a new session. No rolling
window or longer-context behavior has been qualified.

An enabled session encodes only the new key, uses the squared norm for
the diagonal, and visits prior keys in causal order. The value reduction
visits contiguous lanes of each stored row with the same per-lane order
as the batch path. Only the newest prediction is returned. OFF keeps
a position counter and returns an exact copy, with no row or key history.
Rewinding discards suffix rows and keys logically. It does not securely
erase allocator storage. Discard the whole session between sequences.

## Cost and scope

With q positions already present, the next forward pass scores q pairs
and reduces q + 1 value vectors. Total sequence work remains quadratic.
For B = 4 at 64 positions, the packed-key payload is 82,432 bytes,
original values take 524,288 bytes, and f64 scratch takes 16,384 bytes.
These figures exclude temporary scores, returned predictions, allocation
capacity, headers and allocator overhead. They do not predict process RSS.

Run from the workspace with locked dependencies:

```sh
cargo test --locked -p sml-qwl07 --lib boolean::dense_memory::calibrated::planes
cargo run --locked --release -p sml-qwl07 --example qwl_plane_stream
```

The example verifies every probability and output bit on 16 synthetic
episodes of 49 tokens at each precision, warms both methods, then alternates
their order for six pairs. The batch reference computes each episode
once and returns all predictions. The incremental path processes each
token once and drops its prediction after consumption. Allocation lifetimes
differ. Report raw times and the median of within-round batch/stream ratios.
This is a software check. It includes no model weights, graph injection,
physical capture or task evaluation. Recheck parity on the retained
layer-11 split via a separately pinned RemoteOps replay before graph trials.
