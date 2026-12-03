# SML-BCD/5 — certified local ANF pruning

Offline optimization of a frozen native LocalAnfNetwork, returning a new
network, never changing the original, routing, or active tutor campaigns.
No additional dependency. It supports the existing native multi-input ABI.

For each state gate and readout, union the supports of nonzero ANF terms.
Keep the essential coordinates in their original order, project the old
complete truth table onto those coordinates, construct a native gate,
and check its actual complete truth table against every original address.
Reject any disagreement. Constant gates retain one dummy input because
LocalAnfGate requires positive fan-in. Source positions and state/input
widths are preserved.

Local equality for every input implies equality of the synchronous network
transition and readout, hence by induction every trajectory from the same
state under identical inputs. This is a frozen-function guarantee, not
equivalence of subsequent training dynamics or rewiring. A zero observed
intervention alone never authorizes removal.

Count logical coefficient bits, actual packed u64 payload words, and
declared gate input reads separately. These omit allocation metadata,
wiring bytes, cache traffic and wall time. No production speed claim.

Synthetic fixture: seven state gates with eight wired inputs and two
essential inputs; one constant readout with two wired inputs. Expected
logical bits 1796 -> 30, packed coefficient words 29 -> 8,
declared per-step input reads 58 -> 15. Check 1796 original table
addresses, all 128 initial states across a fixed four-step input sequence,
idempotence, exhaustive 256 three-input functions against direct scalar
evaluation, and native multi-input lane state parity. These are fixture
expectations, not measured 25B inference savings.

Next: qualify on independently frozen recurrent networks and compare
bit-sliced and scalar execution, physical allocation and runtime before
introducing a routing or training integration.

Reproduce: cargo test --locked -p sml-core --lib boolean_causal_pruning
