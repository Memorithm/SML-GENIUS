#!/usr/bin/env bash
# SML-BCD four-backend comparison: run and audit. Usage: four-backends.sh EVIDENCE_DIR
# Expects target/release/examples/boolean_causal_four_backends and target/release/examples/boolean_causal_multiregime to be built.
set -euo pipefail
out="$1"
bash scripts/bcd/timev.sh "$out/resources.txt" timeout 480s target/release/examples/boolean_causal_four_backends > "$out/panel.csv"
python3 - "$out/panel.csv" <<'PY'
import collections, csv, itertools, statistics, sys
cases = collections.defaultdict(list)
with open(sys.argv[1], newline="") as f:
    rows = list(csv.DictReader(f))
assert len(rows) == 7168, len(rows)
names = ("scalar", "packed", "sparse", "hybrid")
expected = set((f, w, k, h, n) for f, w, k, h, n in itertools.product(
    ("Local", "Modular", "Dispersed", "Hub"), (16,64,128),
    (3,8), (8,32), (1,4,16,63,64,128)) if n <= w)
for row in rows:
    key = (row["family"], *(int(row[x]) for x in ("width","fan_in","horizon","sources")))
    cases[key].append(row)
assert set(cases) == expected
print("family,width,fan_in,horizon,sources,density,fastest,scalar_ns,packed_ns,sparse_ns,hybrid_ns")
wins = collections.Counter()
for key, group in sorted(cases.items()):
    _, w, k, h, n = key
    assert len(group) == 32
    assert len({(r["repeat"],r["backend"]) for r in group}) == 32
    assert len({(r["repeat"],r["position"]) for r in group}) == 32
    density = set()
    for r in group:
        repeat, position = int(r["repeat"]), int(r["position"])
        assert 0 <= repeat < 8 and 0 <= position < 4
        offset = position if repeat < 4 else 3-position
        assert r["backend"] == names[(repeat+offset)%4]
        assert int(r["elapsed_ns"]) > 0
        assert int(r["logical_gates"]) == (n+1)*h*(w+1)
        assert int(r["possible_coordinates"]) == w*h*n
        changed = int(r["changed_coordinates"])
        assert 0 <= changed <= w*h*n
        density.add(changed)
        for field in ("scalar_calls","word_calls","edge_visits","buffer_entries"):
            assert int(r[field]) >= 0
    assert len(density) == 1
    med = {b: statistics.median(int(r["elapsed_ns"]) for r in group if r["backend"]==b) for b in names}
    best = min(names, key=med.__getitem__)
    wins[best] += 1
    print(*key, next(iter(density))/(w*h*n), best, *(med[b] for b in names), sep=",")
print("BCD17_CASES", len(cases), "WINNERS", dict(wins))
PY
cat "$out/resources.txt"
cargo run --locked --release -p sml-bcd --example boolean_causal_multiregime -- "$out/panel.csv" | tee "$out/transfer.csv"
