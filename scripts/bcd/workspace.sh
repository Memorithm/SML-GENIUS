#!/usr/bin/env bash
# SML-BCD workspace reuse qualification: run and audit. Usage: workspace.sh EVIDENCE_DIR
# Expects target/release/examples/boolean_causal_workspace to be built.
set -euo pipefail
out="$1"
bash scripts/bcd/timev.sh "$out/resources.txt" timeout 480s target/release/examples/boolean_causal_workspace > "$out/panel.csv"
python3 - "$out" <<'PY' | tee "$out/audit.txt"
import collections, csv, itertools, statistics, sys
from pathlib import Path
out=Path(sys.argv[1])
cases=collections.defaultdict(list)
with (out/"panel.csv").open(newline="") as stream:
    for r in csv.DictReader(stream):
        key=(*(int(r[x]) for x in ("width","fan_in","horizon","sources")),r["mode"])
        cases[key].append(r)
assert set(cases)==set(itertools.product((32,128),(3,8),(4,16),(1,16),("full","local")))
print("width,fan_in,horizon,sources,mode,fresh_median_ns,reused_median_ns,paired_speedup")
wins=0
for key,rows in sorted(cases.items()):
    assert len(rows)==7
    assert {int(r["repeat"]) for r in rows}==set(range(7))
    for r in rows:
        assert int(r["panels"])==8
        assert r["first"]==("fresh" if int(r["repeat"])%2==0 else "reused")
        assert all(int(r[x])>0 for x in ("fresh_ns","reused_ns"))
    fresh=[int(r["fresh_ns"]) for r in rows]
    reused=[int(r["reused_ns"]) for r in rows]
    ratio=statistics.median(a/b for a,b in zip(fresh,reused))
    wins+=ratio>1
    print(*key,statistics.median(fresh),statistics.median(reused),ratio,sep=",")
print("BCD25_CASES",len(cases),"PAIRED_TRIALS",sum(map(len,cases.values())),"REUSE_WINS",wins)
PY
cat "$out/resources.txt"
