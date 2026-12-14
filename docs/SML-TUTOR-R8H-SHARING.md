# SML-TUTOR R8h — synthesizing a shared quadratic route

Use `Notebook::observe_sharing` to opt in. When R8g returns Full for
an exact affine skill, try each indexed affine route with the same guard.
For inner Boolean routes x, y and a non-guard input bit s, construct
x XOR (s AND (x XOR y)) and the reverse selection. Distribute over
the affine terms, using s² = s and the original quadratic packing.
This keeps the existing snapshot format and the 128-slot limit.

A route is only a hypothesis. For each distinct archived assignment of
the source, intersect operation choices over the entire input domain.
Repeat for the incoming skill using its predictions. Publish the new
witness and remap all versions only if every proof succeeds. No teacher
labels are collected by synthesis. Its additional budget is 256 domains
(16,777,216 coordinate checks), separate from R8g. A limited search
returns Full without changing the generation.

## Reproduction

```sh
cargo test --locked -p sml-core --lib shared_route -- --nocapture
```

The synthetic bank contains 0, the indicator of a < 128, twice the
indicator of a >= 128, and 3. Odd b selects 3. On even b, the first
lesson needs parity of a masked by 7 only on the lower half. The new
lesson needs parity masked by 28 only on the upper half. Outside each
relevant half the zero and corresponding indicator operations agree.
The shared predicate uses the high bit of a to switch between parities.
Four quadratic terms remain after cancellation.

At saturation R8g cannot admit the second function. R8h remaps two
versions of the first and admits the second. After binary restore the
test compares 130 revisions including a repeat across all 65,536 inputs
(8,519,680 comparisons). A second key requiring the original parity on
both halves vetoes replacement. A separate test checks selector terms,
bias and serialization. This constructed collision pattern gives no
estimate of admission frequency on natural lessons.
