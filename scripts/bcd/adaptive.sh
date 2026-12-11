#!/usr/bin/env bash
# SML-BCD adaptive report qualification: run and audit. Usage: adaptive.sh EVIDENCE_DIR
# Expects target/release/examples/boolean_causal_adaptive to be built.
set -euo pipefail
out="$1"
bash scripts/bcd/timev.sh "$out/resources.txt" timeout 480s target/release/examples/boolean_causal_adaptive > "$out/panel.csv"
python3 - "$out" <<'PY' | tee "$out/audit.txt"
import collections, csv, itertools, statistics, sys
from pathlib import Path
out=Path(sys.argv[1])
cases=collections.defaultdict(list)
with (out/"panel.csv").open(newline="") as stream:
    for row in csv.DictReader(stream):
        r={k:int(v) for k,v in row.items()}
        cases[tuple(r[k] for k in ("width","horizon","sources","pattern"))].append(r)
assert set(cases)==set(itertools.product((32,128,256),(16,128),(1,16),range(4)))
print("width,horizon,sources,pattern,raw_bytes,legacy_bytes,adaptive_bytes,convert_median_ns,decode_median_ns")
improved=0
raw_total=legacy_total=adaptive_total=0
for key,rows in sorted(cases.items()):
    assert len(rows)==7
    assert {r["repeat"] for r in rows}==set(range(7))
    sizes={tuple(r[k] for k in ("raw_bytes","legacy_bytes","adaptive_bytes")) for r in rows}
    assert len(sizes)==1
    raw,legacy,adaptive=next(iter(sizes))
    assert 0<adaptive<=min(raw,legacy)
    assert all(r["convert_ns"]>0 and r["decode_ns"]>0 for r in rows)
    improved+=adaptive<legacy
    raw_total+=raw
    legacy_total+=legacy
    adaptive_total+=adaptive
    print(*key,raw,legacy,adaptive,statistics.median(r["convert_ns"] for r in rows),statistics.median(r["decode_ns"] for r in rows),sep=",")
print("BCD29_CASES",len(cases),"ROUNDTRIPS",sum(map(len,cases.values())),"IMPROVED",improved)
print("BCD29_BYTES",raw_total,legacy_total,adaptive_total)
PY
cat "$out/resources.txt"
