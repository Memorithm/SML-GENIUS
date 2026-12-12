#!/usr/bin/env bash
# SML-BCD compact report qualification: run and audit. Usage: compact.sh EVIDENCE_DIR
# Expects target/release/examples/boolean_causal_compact to be built.
set -euo pipefail
out="$1"
bash scripts/bcd/timev.sh "$out/resources.txt" timeout 480s target/release/examples/boolean_causal_compact > "$out/panel.csv"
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
print("width,horizon,sources,pattern,raw_bytes,compact_bytes,owned_bytes,retained_bytes,encode_median_ns,decode_median_ns")
wins=0
for key,rows in sorted(cases.items()):
    assert len(rows)==7
    assert {r["repeat"] for r in rows}==set(range(7))
    sizes={tuple(r[k] for k in ("raw_bytes","compact_bytes","owned_bytes","retained_bytes")) for r in rows}
    assert len(sizes)==1
    raw,compact,owned,retained=next(iter(sizes))
    assert 0<compact<=retained and raw>0 and owned>0
    assert all(r["encode_ns"]>0 and r["decode_ns"]>0 for r in rows)
    wins+=compact<raw
    print(*key,raw,compact,owned,retained,statistics.median(r["encode_ns"] for r in rows),statistics.median(r["decode_ns"] for r in rows),sep=",")
print("BCD27_CASES",len(cases),"ROUNDTRIPS",sum(map(len,cases.values())),"SMALLER_PAYLOAD_CASES",wins)
PY
cat "$out/resources.txt"
