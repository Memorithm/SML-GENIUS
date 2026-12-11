#!/usr/bin/env bash
# SML-BCD selective reader qualification: run and audit. Usage: selective.sh EVIDENCE_DIR
# Expects target/release/examples/boolean_causal_selective to be built.
set -euo pipefail
out="$1"
bash scripts/bcd/timev.sh "$out/resources.txt" timeout 480s target/release/examples/boolean_causal_selective > "$out/panel.csv"
python3 - "$out" <<'PY' | tee "$out/audit.txt"
import collections, csv, itertools, statistics, sys
from pathlib import Path
out=Path(sys.argv[1])
cases=collections.defaultdict(list)
fields=("width","horizon","sources","pattern","format","window")
with (out/"panel.csv").open(newline="") as stream:
    for r in csv.DictReader(stream):
        cases[tuple(int(r[k]) for k in fields)].append(r)
assert set(cases)==set(itertools.product((32,128,256),(16,128),(1,16),range(4),(1,2),(0,1)))
print("width,horizon,sources,pattern,format,window,full_median_ns,selective_median_ns,paired_speedup,bytes,coordinates")
wins=0
for key,rows in sorted(cases.items()):
    assert len(rows)==7
    assert {int(r["repeat"]) for r in rows}==set(range(7))
    for r in rows:
        assert r["first"]==("full" if int(r["repeat"])%2==0 else "selective")
        assert int(r["full_ns"])>0 and int(r["selective_ns"])>0
        assert int(r["bytes"])>0 and 0<=int(r["coordinates"])<=key[0]
    assert len({(r["bytes"],r["coordinates"]) for r in rows})==1
    full=[int(r["full_ns"]) for r in rows]
    selective=[int(r["selective_ns"]) for r in rows]
    ratio=statistics.median(a/b for a,b in zip(full,selective))
    wins+=ratio>1
    print(*key,statistics.median(full),statistics.median(selective),ratio,rows[0]["bytes"],rows[0]["coordinates"],sep=",")
print("BCD30_CASES",len(cases),"PAIRED_TRIALS",sum(map(len,cases.values())),"SELECTIVE_WINS",wins)
PY
cat "$out/resources.txt"
