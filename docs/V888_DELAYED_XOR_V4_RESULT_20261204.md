# V888 delayed-XOR, protocol v4 — result (2026-12-04)

Protocol `sml.v888-delayed-xor/v4` (echo-state dynamics), declared before the
run in `docs/V888_DELAYED_XOR_V4_PROTOCOL.md` (SHA-256
`14e1a3b4eb22e3eff71f366fbf870cebcef206cb022e612e4ea99b8421778ec4`, printed by
all 12 case files). One run, no re-runs, analysis exactly as declared.

- Thor run: scirust Actions run 47413804935 (`protocol=v4`), runner
  `tarek-scirust-arm64-01`, aarch64, Rust 1.89.0.
- SML commit: `3bea541210470482a71fdc2dca93c9a0bb31d304` (declaration commit);
  `cargo test --release -p sml-core --lib v888_`: 33 passed on Thor.
- Binary SHA-256: `d769fcafad9dda6f7ced91e487961cd8820e41b2d4fcca0e26c1a074bd0e24c0`.

## Verdict per the declared rules

**Null.** The new dynamics work: this time the regime is informative. On the
primary target (delayed XOR), the three quadratic-kernel pairs are
informative, and the reference is ahead of no matched control. Wins against
each control are 1 to 4 of 12 cases, against the required 10. The linear-ridge
XOR pairs are uninformative, as expected: a linear readout cannot express XOR
from inputs that enter on separate nodes. On the secondary target (delayed
recall), all six pairs are informative, and again there is no difference
(wins 2–6 of 12).

`topology_advantage_claim=false biological_claim=false promotion=false`.

## What the run shows

1. **v4 fixes what v1–v3 lacked.** The echo-state reservoirs carry readable,
   graded memory. Recall is about 0.9 at d = 1 and 0.83–0.87 at d = 2 with
   the linear readout, then falls to chance by d = 8–12. Kernel XOR reaches
   0.77–0.87 at d = 1. Capacity grows with the readout budget (recall, linear
   ridge, ρ = 0.9: 0.56 at K = 4 → 0.68 at K = 64).
2. **The arms are indistinguishable.** For every rail, readout and target,
   reference and matched controls sit within about 0.01 of each other in mean
   capacity, and the case-by-case counts are balanced.
3. **The spectral radius changes little.** ρ = 0.9 and 1.1 give slightly more
   memory than 0.5 (recall C ≈ 0.64 vs 0.61), but the ordering of arms does
   not change.

## Consequence

Four declared protocols (v1–v4) agree. On the 12 BOOL-0.2a cases, the
BANC-derived reference topology gives no delayed-XOR or delayed-recall
advantage over degree-, reciprocity- and block-matched controls. That holds
for Boolean, integer and spiking rails (v1–v3) and for a continuous echo-state
regime (v4) whose memory is clearly measurable. The null is now about the
graph, not the harness. Further versions of this task are not expected to
change it. A different question, for example another task or other cases,
would need its own declaration.

## Declared output as printed on Thor

# V888 delayed-XOR (sml.v888-delayed-xor/v4), 12 cases, held-out accuracy, chance 0.5

## 1. Controls (mean over cases)

| target | control | readout | d=1 | d=2 | d=4 | d=8 | d=12 | d=16 | d=24 |
|---|---|---|---:|---:|---:|---:|---:|---:|---:|
| recall | control_no_reservoir | kernel_quadratic | 0.485 | 0.508 | 0.470 | 0.488 | 0.499 | 0.498 | 0.504 |
| recall | control_no_reservoir | ridge_linear | 0.485 | 0.508 | 0.470 | 0.488 | 0.498 | 0.512 | 0.504 |
| recall | control_shift_register | kernel_quadratic | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| recall | control_shift_register | ridge_linear | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| xor | control_no_reservoir | kernel_quadratic | 0.503 | 0.508 | 0.470 | 0.488 | 0.499 | 0.498 | 0.504 |
| xor | control_no_reservoir | ridge_linear | 0.503 | 0.508 | 0.470 | 0.488 | 0.499 | 0.498 | 0.504 |
| xor | control_shift_register | kernel_quadratic | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 |
| xor | control_shift_register | ridge_linear | 0.477 | 0.485 | 0.500 | 0.523 | 0.521 | 0.469 | 0.480 |

## 2. Capacity curves, target xor (mean over cases)

| rail | readout | arm | C | K=4 | K=8 | K=16 | K=32 | K=64 | d=1 | d=2 | d=4 | d=8 | d=12 | d=16 | d=24 |
|---|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| esn_r05 | kernel_quadratic | degree | 0.540 | 0.534 | 0.555 | 0.548 | 0.539 | 0.525 | 0.789 | 0.547 | 0.475 | 0.491 | 0.500 | 0.488 | 0.490 |
| esn_r05 | kernel_quadratic | degree_reciprocal | 0.536 | 0.532 | 0.547 | 0.547 | 0.533 | 0.521 | 0.782 | 0.529 | 0.474 | 0.490 | 0.500 | 0.487 | 0.490 |
| esn_r05 | kernel_quadratic | degree_reciprocal_block | 0.536 | 0.538 | 0.544 | 0.545 | 0.530 | 0.521 | 0.778 | 0.530 | 0.474 | 0.491 | 0.499 | 0.487 | 0.491 |
| esn_r05 | kernel_quadratic | edge_count | 0.542 | 0.539 | 0.551 | 0.549 | 0.546 | 0.528 | 0.817 | 0.541 | 0.475 | 0.493 | 0.498 | 0.486 | 0.489 |
| esn_r05 | kernel_quadratic | reference | 0.537 | 0.540 | 0.547 | 0.544 | 0.532 | 0.523 | 0.802 | 0.522 | 0.473 | 0.490 | 0.499 | 0.487 | 0.489 |
| esn_r05 | ridge_linear | degree | 0.493 | 0.490 | 0.491 | 0.492 | 0.495 | 0.495 | 0.494 | 0.498 | 0.484 | 0.501 | 0.501 | 0.484 | 0.485 |
| esn_r05 | ridge_linear | degree_reciprocal | 0.492 | 0.490 | 0.492 | 0.493 | 0.494 | 0.494 | 0.496 | 0.497 | 0.483 | 0.501 | 0.501 | 0.484 | 0.486 |
| esn_r05 | ridge_linear | degree_reciprocal_block | 0.493 | 0.488 | 0.492 | 0.494 | 0.495 | 0.494 | 0.494 | 0.500 | 0.483 | 0.501 | 0.501 | 0.484 | 0.486 |
| esn_r05 | ridge_linear | edge_count | 0.492 | 0.486 | 0.491 | 0.494 | 0.494 | 0.494 | 0.493 | 0.497 | 0.485 | 0.499 | 0.502 | 0.482 | 0.487 |
| esn_r05 | ridge_linear | reference | 0.492 | 0.484 | 0.490 | 0.494 | 0.496 | 0.495 | 0.490 | 0.498 | 0.485 | 0.501 | 0.502 | 0.483 | 0.485 |
| esn_r09 | kernel_quadratic | degree | 0.557 | 0.540 | 0.572 | 0.570 | 0.560 | 0.545 | 0.824 | 0.580 | 0.506 | 0.510 | 0.500 | 0.491 | 0.491 |
| esn_r09 | kernel_quadratic | degree_reciprocal | 0.554 | 0.539 | 0.564 | 0.566 | 0.559 | 0.542 | 0.823 | 0.557 | 0.499 | 0.512 | 0.502 | 0.492 | 0.492 |
| esn_r09 | kernel_quadratic | degree_reciprocal_block | 0.554 | 0.544 | 0.568 | 0.565 | 0.556 | 0.540 | 0.824 | 0.567 | 0.501 | 0.505 | 0.502 | 0.491 | 0.491 |
| esn_r09 | kernel_quadratic | edge_count | 0.554 | 0.546 | 0.563 | 0.560 | 0.557 | 0.546 | 0.868 | 0.560 | 0.484 | 0.500 | 0.497 | 0.486 | 0.486 |
| esn_r09 | kernel_quadratic | reference | 0.552 | 0.548 | 0.564 | 0.565 | 0.551 | 0.534 | 0.839 | 0.556 | 0.491 | 0.502 | 0.501 | 0.489 | 0.489 |
| esn_r09 | ridge_linear | degree | 0.493 | 0.490 | 0.494 | 0.494 | 0.494 | 0.496 | 0.493 | 0.500 | 0.488 | 0.500 | 0.502 | 0.486 | 0.486 |
| esn_r09 | ridge_linear | degree_reciprocal | 0.493 | 0.488 | 0.495 | 0.494 | 0.494 | 0.495 | 0.492 | 0.501 | 0.487 | 0.495 | 0.504 | 0.488 | 0.485 |
| esn_r09 | ridge_linear | degree_reciprocal_block | 0.494 | 0.491 | 0.494 | 0.495 | 0.495 | 0.495 | 0.495 | 0.502 | 0.485 | 0.498 | 0.504 | 0.489 | 0.487 |
| esn_r09 | ridge_linear | edge_count | 0.493 | 0.488 | 0.494 | 0.494 | 0.495 | 0.495 | 0.495 | 0.501 | 0.483 | 0.498 | 0.503 | 0.487 | 0.487 |
| esn_r09 | ridge_linear | reference | 0.493 | 0.485 | 0.495 | 0.496 | 0.496 | 0.496 | 0.491 | 0.500 | 0.488 | 0.497 | 0.505 | 0.486 | 0.488 |
| esn_r11 | kernel_quadratic | degree | 0.556 | 0.541 | 0.569 | 0.569 | 0.557 | 0.545 | 0.773 | 0.563 | 0.503 | 0.503 | 0.510 | 0.514 | 0.529 |
| esn_r11 | kernel_quadratic | degree_reciprocal | 0.553 | 0.539 | 0.562 | 0.566 | 0.557 | 0.542 | 0.781 | 0.540 | 0.497 | 0.502 | 0.510 | 0.515 | 0.525 |
| esn_r11 | kernel_quadratic | degree_reciprocal_block | 0.553 | 0.538 | 0.565 | 0.566 | 0.554 | 0.541 | 0.772 | 0.549 | 0.504 | 0.506 | 0.509 | 0.511 | 0.519 |
| esn_r11 | kernel_quadratic | edge_count | 0.554 | 0.548 | 0.562 | 0.559 | 0.554 | 0.548 | 0.819 | 0.551 | 0.487 | 0.500 | 0.504 | 0.504 | 0.514 |
| esn_r11 | kernel_quadratic | reference | 0.551 | 0.540 | 0.562 | 0.566 | 0.553 | 0.537 | 0.791 | 0.554 | 0.489 | 0.499 | 0.506 | 0.506 | 0.515 |
| esn_r11 | ridge_linear | degree | 0.495 | 0.491 | 0.494 | 0.496 | 0.497 | 0.496 | 0.491 | 0.498 | 0.488 | 0.499 | 0.506 | 0.492 | 0.489 |
| esn_r11 | ridge_linear | degree_reciprocal | 0.495 | 0.495 | 0.495 | 0.496 | 0.495 | 0.495 | 0.496 | 0.502 | 0.485 | 0.498 | 0.506 | 0.492 | 0.485 |
| esn_r11 | ridge_linear | degree_reciprocal_block | 0.495 | 0.492 | 0.496 | 0.496 | 0.497 | 0.495 | 0.494 | 0.504 | 0.486 | 0.500 | 0.506 | 0.492 | 0.485 |
| esn_r11 | ridge_linear | edge_count | 0.495 | 0.494 | 0.494 | 0.495 | 0.497 | 0.497 | 0.497 | 0.498 | 0.489 | 0.497 | 0.506 | 0.491 | 0.489 |
| esn_r11 | ridge_linear | reference | 0.496 | 0.492 | 0.496 | 0.496 | 0.497 | 0.498 | 0.495 | 0.501 | 0.490 | 0.499 | 0.509 | 0.490 | 0.485 |

## 3. Paired comparison of capacity C, target xor (primary), reference vs each control (margin 0.01)

| rail | readout | informative | vs degree (W/T/L) | vs degree_reciprocal (W/T/L) | vs degree_reciprocal_block (W/T/L) | vs edge_count (W/T/L) | verdict |
|---|---|---|---|---|---|---|---|
| esn_r05 | kernel_quadratic | yes | 2/8/2 | 4/6/2 | 2/8/2 | 3/6/3 | no difference |
| esn_r05 | ridge_linear | no | 0/12/0 | 0/12/0 | 0/12/0 | 0/12/0 | uninformative |
| esn_r09 | kernel_quadratic | yes | 1/8/3 | 3/7/2 | 1/8/3 | 3/3/6 | no difference |
| esn_r09 | ridge_linear | no | 0/12/0 | 0/12/0 | 0/12/0 | 0/12/0 | uninformative |
| esn_r11 | kernel_quadratic | yes | 1/8/3 | 4/4/4 | 3/6/3 | 3/3/6 | no difference |
| esn_r11 | ridge_linear | no | 0/12/0 | 0/12/0 | 0/12/0 | 0/12/0 | uninformative |

## 4. Capacity curves, target recall (mean over cases)

| rail | readout | arm | C | K=4 | K=8 | K=16 | K=32 | K=64 | d=1 | d=2 | d=4 | d=8 | d=12 | d=16 | d=24 |
|---|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| esn_r05 | kernel_quadratic | degree | 0.570 | 0.530 | 0.574 | 0.581 | 0.582 | 0.584 | 0.908 | 0.621 | 0.487 | 0.489 | 0.488 | 0.506 | 0.493 |
| esn_r05 | kernel_quadratic | degree_reciprocal | 0.565 | 0.536 | 0.561 | 0.572 | 0.577 | 0.579 | 0.889 | 0.608 | 0.482 | 0.488 | 0.488 | 0.506 | 0.494 |
| esn_r05 | kernel_quadratic | degree_reciprocal_block | 0.564 | 0.531 | 0.567 | 0.574 | 0.571 | 0.578 | 0.874 | 0.615 | 0.482 | 0.489 | 0.488 | 0.506 | 0.494 |
| esn_r05 | kernel_quadratic | edge_count | 0.563 | 0.543 | 0.565 | 0.567 | 0.568 | 0.570 | 0.898 | 0.597 | 0.478 | 0.490 | 0.482 | 0.505 | 0.490 |
| esn_r05 | kernel_quadratic | reference | 0.569 | 0.546 | 0.566 | 0.578 | 0.576 | 0.577 | 0.923 | 0.609 | 0.478 | 0.489 | 0.486 | 0.505 | 0.492 |
| esn_r05 | ridge_linear | degree | 0.613 | 0.540 | 0.612 | 0.630 | 0.639 | 0.646 | 0.906 | 0.814 | 0.587 | 0.493 | 0.475 | 0.515 | 0.502 |
| esn_r05 | ridge_linear | degree_reciprocal | 0.610 | 0.544 | 0.599 | 0.626 | 0.639 | 0.643 | 0.889 | 0.834 | 0.560 | 0.494 | 0.475 | 0.517 | 0.503 |
| esn_r05 | ridge_linear | degree_reciprocal_block | 0.605 | 0.535 | 0.596 | 0.622 | 0.631 | 0.641 | 0.872 | 0.823 | 0.554 | 0.493 | 0.475 | 0.517 | 0.502 |
| esn_r05 | ridge_linear | edge_count | 0.608 | 0.565 | 0.600 | 0.616 | 0.625 | 0.632 | 0.897 | 0.830 | 0.540 | 0.487 | 0.479 | 0.516 | 0.505 |
| esn_r05 | ridge_linear | reference | 0.610 | 0.550 | 0.604 | 0.624 | 0.635 | 0.638 | 0.924 | 0.834 | 0.529 | 0.490 | 0.474 | 0.517 | 0.502 |
| esn_r09 | kernel_quadratic | degree | 0.594 | 0.535 | 0.593 | 0.609 | 0.615 | 0.616 | 0.908 | 0.658 | 0.564 | 0.522 | 0.498 | 0.510 | 0.496 |
| esn_r09 | kernel_quadratic | degree_reciprocal | 0.585 | 0.538 | 0.576 | 0.595 | 0.607 | 0.610 | 0.890 | 0.650 | 0.531 | 0.523 | 0.495 | 0.512 | 0.495 |
| esn_r09 | kernel_quadratic | degree_reciprocal_block | 0.583 | 0.531 | 0.580 | 0.596 | 0.600 | 0.607 | 0.874 | 0.656 | 0.532 | 0.519 | 0.494 | 0.508 | 0.495 |
| esn_r09 | kernel_quadratic | edge_count | 0.584 | 0.556 | 0.585 | 0.590 | 0.591 | 0.599 | 0.898 | 0.691 | 0.508 | 0.506 | 0.488 | 0.504 | 0.493 |
| esn_r09 | kernel_quadratic | reference | 0.586 | 0.549 | 0.579 | 0.598 | 0.601 | 0.603 | 0.923 | 0.665 | 0.512 | 0.509 | 0.492 | 0.508 | 0.493 |
| esn_r09 | ridge_linear | degree | 0.648 | 0.554 | 0.639 | 0.670 | 0.684 | 0.692 | 0.907 | 0.842 | 0.657 | 0.579 | 0.512 | 0.535 | 0.503 |
| esn_r09 | ridge_linear | degree_reciprocal | 0.641 | 0.554 | 0.630 | 0.662 | 0.676 | 0.684 | 0.889 | 0.859 | 0.635 | 0.561 | 0.508 | 0.535 | 0.501 |
| esn_r09 | ridge_linear | degree_reciprocal_block | 0.635 | 0.544 | 0.626 | 0.656 | 0.667 | 0.681 | 0.873 | 0.849 | 0.633 | 0.556 | 0.502 | 0.531 | 0.499 |
| esn_r09 | ridge_linear | edge_count | 0.641 | 0.580 | 0.631 | 0.657 | 0.666 | 0.671 | 0.897 | 0.836 | 0.667 | 0.551 | 0.501 | 0.534 | 0.502 |
| esn_r09 | ridge_linear | reference | 0.640 | 0.559 | 0.635 | 0.662 | 0.669 | 0.676 | 0.924 | 0.870 | 0.620 | 0.538 | 0.500 | 0.530 | 0.500 |
| esn_r11 | kernel_quadratic | degree | 0.596 | 0.534 | 0.594 | 0.611 | 0.619 | 0.620 | 0.901 | 0.656 | 0.533 | 0.510 | 0.503 | 0.529 | 0.537 |
| esn_r11 | kernel_quadratic | degree_reciprocal | 0.588 | 0.538 | 0.577 | 0.598 | 0.613 | 0.615 | 0.879 | 0.659 | 0.505 | 0.507 | 0.504 | 0.529 | 0.535 |
| esn_r11 | kernel_quadratic | degree_reciprocal_block | 0.585 | 0.533 | 0.576 | 0.600 | 0.605 | 0.610 | 0.862 | 0.660 | 0.505 | 0.509 | 0.505 | 0.526 | 0.527 |
| esn_r11 | kernel_quadratic | edge_count | 0.585 | 0.548 | 0.586 | 0.594 | 0.598 | 0.601 | 0.884 | 0.694 | 0.487 | 0.492 | 0.495 | 0.520 | 0.524 |
| esn_r11 | kernel_quadratic | reference | 0.588 | 0.538 | 0.580 | 0.603 | 0.608 | 0.610 | 0.899 | 0.684 | 0.493 | 0.496 | 0.501 | 0.518 | 0.525 |
| esn_r11 | ridge_linear | degree | 0.641 | 0.539 | 0.624 | 0.663 | 0.687 | 0.694 | 0.903 | 0.837 | 0.632 | 0.534 | 0.508 | 0.538 | 0.536 |
| esn_r11 | ridge_linear | degree_reciprocal | 0.634 | 0.539 | 0.616 | 0.653 | 0.676 | 0.685 | 0.885 | 0.847 | 0.616 | 0.513 | 0.499 | 0.540 | 0.536 |
| esn_r11 | ridge_linear | degree_reciprocal_block | 0.633 | 0.535 | 0.619 | 0.655 | 0.672 | 0.683 | 0.875 | 0.847 | 0.624 | 0.517 | 0.499 | 0.535 | 0.531 |
| esn_r11 | ridge_linear | edge_count | 0.629 | 0.555 | 0.613 | 0.651 | 0.662 | 0.665 | 0.897 | 0.819 | 0.651 | 0.493 | 0.490 | 0.533 | 0.520 |
| esn_r11 | ridge_linear | reference | 0.634 | 0.549 | 0.622 | 0.657 | 0.667 | 0.674 | 0.916 | 0.855 | 0.617 | 0.508 | 0.487 | 0.529 | 0.524 |

## 5. Paired comparison of capacity C, target recall (secondary, descriptive only), reference vs each control (margin 0.01)

| rail | readout | informative | vs degree (W/T/L) | vs degree_reciprocal (W/T/L) | vs degree_reciprocal_block (W/T/L) | vs edge_count (W/T/L) | verdict |
|---|---|---|---|---|---|---|---|
| esn_r05 | kernel_quadratic | yes | 3/6/3 | 5/6/1 | 4/7/1 | 3/5/4 | no difference |
| esn_r05 | ridge_linear | yes | 3/6/3 | 5/5/2 | 5/5/2 | 2/5/5 | no difference |
| esn_r09 | kernel_quadratic | yes | 2/6/4 | 6/3/3 | 5/5/2 | 4/3/5 | no difference |
| esn_r09 | ridge_linear | yes | 3/6/3 | 5/5/2 | 5/5/2 | 3/3/6 | no difference |
| esn_r11 | kernel_quadratic | yes | 2/7/3 | 4/6/2 | 5/5/2 | 3/4/5 | no difference |
| esn_r11 | ridge_linear | yes | 4/6/2 | 6/4/2 | 5/5/2 | 3/4/5 | no difference |

topology_advantage_claim=false biological_claim=false promotion=false

## Evidence hashes (`results.sha256`)

```
96aa5e4f6c3f08d546f57b80f0cb0a0b418d88087706b5166a8369b86624a8a3  ranked-n2048-s17.tsv
0726fc6415777344309c76f98d92dd3b1ae2f6df07983866bd47ce67d0e31bb3  ranked-n2048-s29.tsv
85809e6c77bce7d49af1f4ebab70de2d0fa6e4727cc6bffa686a0ab9911ba61c  ranked-n2048-s43.tsv
0835a25a422e219692a53223771f0e716ac72a36779229290bf0c97f3d89db58  weak_bfs-n128-s17.tsv
996e29ae8d60ae9187b105e2af8c91ed7e9c3f84d9271dab69dd6141f0024b1c  weak_bfs-n128-s29.tsv
6ca5c89b0d252c36b1d8f8264edda87343f1ae3c05729b166e451e75a5ed26e0  weak_bfs-n128-s43.tsv
5231adc81a3727d72471a42c986e53d3cecf0ce7ecd10b0fa93c289ebd8ced80  weak_bfs-n2048-s17.tsv
5e636f4a7bf0f676453588af46e8268beda24b205af743cf56f495bf9157d154  weak_bfs-n2048-s29.tsv
ef139201cd49b1a3beae2a9d3ff506270dc23c2930c7ee2e4087ba4e7eb005d6  weak_bfs-n2048-s43.tsv
c611aef9a494c7b412347a759e391c8a8cce2a52ecee4a8ee422b7234233d86d  weak_bfs-n512-s17.tsv
3906ce333075cb0e0baf8a542f44b97513aa6cdec801353ca416144d77c06c4d  weak_bfs-n512-s29.tsv
08c9308d4e927ef1824d8b48e8af3ec8255f02013bcc1415eb29ced03e58dd63  weak_bfs-n512-s43.tsv
```
