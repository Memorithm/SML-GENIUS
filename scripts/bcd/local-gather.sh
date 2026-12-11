#!/usr/bin/env bash
# SML-BCD local gathering qualification: run and audit. Usage: local-gather.sh EVIDENCE_DIR
# Expects target/release/examples/boolean_causal_local_gather to be built.
set -euo pipefail
out="$1"
bash scripts/bcd/timev.sh "$out/resources.txt" timeout 480s target/release/examples/boolean_causal_local_gather > "$out/panel.csv"
python3 - "$out" <<'PY' | tee "$out/audit.txt"
import collections, csv, itertools, statistics, sys
from pathlib import Path
out=Path(sys.argv[1])
cases=collections.defaultdict(list)
fields=("modular","width","fan_in","horizon","sources")
expected={key for key in itertools.product((0,1),(32,128,256),(3,8),(4,24),(1,16,64)) if key[4]<=key[1]}
with (out/"panel.csv").open(newline="") as stream:
    for r in csv.DictReader(stream):
        cases[tuple(int(r[k]) for k in fields)].append(r)
assert set(cases)==expected
print("modular,width,fan_in,horizon,sources,full_median_ns,local_median_ns,paired_speedup,full_words,local_words")
wins=0
for key,rows in sorted(cases.items()):
    _,w,k,h,n=key
    assert len(rows)==7
    assert {int(r["repeat"]) for r in rows}==set(range(7))
    for r in rows:
        assert r["first"]==("full" if int(r["repeat"])%2==0 else "local")
        assert int(r["full_ns"])>0 and int(r["local_ns"])>0
        s=int(r["state_calls"])
        y=int(r["readout_calls"])
        assert 0<=s<=w*h and 0<=y<=h
        assert int(r["local_calls"])==s+y
        assert int(r["local_words"])==k*s+2*y
        assert int(r["full_words"])%(w+1)==0
        assert 0<=int(r["full_words"])<=2*h*(w+1)
    assert len({tuple(r[k] for k in ("full_words","local_words","state_calls","readout_calls","local_calls")) for r in rows})==1
    full=[int(r["full_ns"]) for r in rows]
    local=[int(r["local_ns"]) for r in rows]
    ratio=statistics.median(a/b for a,b in zip(full,local))
    wins+=ratio>1
    print(*key,statistics.median(full),statistics.median(local),ratio,
          rows[0]["full_words"],rows[0]["local_words"],sep=",")
print("BCD24_CASES",len(cases),"PAIRED_TRIALS",sum(map(len,cases.values())),"LOCAL_WINS",wins)
PY
cat "$out/resources.txt"
