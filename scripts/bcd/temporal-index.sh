#!/usr/bin/env bash
# SML-BCD temporal index qualification: run and audit. Usage: temporal-index.sh EVIDENCE_DIR
# Expects target/release/examples/boolean_causal_temporal_index to be built.
set -euo pipefail
out="$1"
bash scripts/bcd/timev.sh "$out/resources.txt" timeout 480s target/release/examples/boolean_causal_temporal_index > "$out/panel.csv"
python3 - "$out" <<'PY' | tee "$out/audit.txt"
import collections, csv, itertools, statistics, sys
from pathlib import Path
out=Path(sys.argv[1])
cases=collections.defaultdict(list)
fields=("width","horizon","sources","pattern","format","queries")
with (out/"panel.csv").open(newline="") as stream:
    for r in csv.DictReader(stream):
        cases[tuple(int(r[k]) for k in fields)].append(r)
assert set(cases)==set(itertools.product((32,128,256),(16,128,512),(1,16),range(4),(1,2),(1,8,32)))
print("width,horizon,sources,pattern,format,queries,source_cold_median_ns,temporal_cold_median_ns,source_query_median_ns,temporal_query_median_ns,paired_cold_speedup,paired_warm_speedup,bytes,index_bytes,checkpoints")
by_count=collections.defaultdict(list)
for key,rows in sorted(cases.items()):
    assert len(rows)==7
    assert {int(r["repeat"]) for r in rows}==set(range(7))
    checkpoints=key[2]*((key[1]+15)//16)
    for r in rows:
        assert r["first"]==("source" if int(r["repeat"])%2==0 else "temporal")
        assert all(int(r[k])>0 for k in ("source_build_ns","source_query_ns","temporal_build_ns","temporal_query_ns","bytes"))
        assert int(r["checkpoints"])==checkpoints
        assert int(r["index_bytes"])>=3072+8*checkpoints
    assert len({(r["bytes"],r["index_bytes"],r["checkpoints"]) for r in rows})==1
    sb=[int(r["source_build_ns"]) for r in rows]
    sq=[int(r["source_query_ns"]) for r in rows]
    tb=[int(r["temporal_build_ns"]) for r in rows]
    tq=[int(r["temporal_query_ns"]) for r in rows]
    sc=[a+b for a,b in zip(sb,sq)]
    tc=[a+b for a,b in zip(tb,tq)]
    cold=statistics.median(a/b for a,b in zip(sc,tc))
    warm=statistics.median(a/b for a,b in zip(sq,tq))
    by_count[key[-1]].append((cold,warm,statistics.median(sc),statistics.median(tc)))
    print(*key,statistics.median(sc),statistics.median(tc),statistics.median(sq),statistics.median(tq),cold,warm,rows[0]["bytes"],rows[0]["index_bytes"],checkpoints,sep=",")
for n,rows in sorted(by_count.items()):
    print("BCD32_QUERY_COUNT",n,"CASES",len(rows),"COLD_WINS",sum(r[0]>1 for r in rows),"WARM_WINS",sum(r[1]>1 for r in rows),"SUM_MEDIANS_COLD_RATIO",sum(r[2] for r in rows)/sum(r[3] for r in rows))
print("BCD32_CASES",len(cases),"PAIRED_TRIALS",sum(map(len,cases.values())))
PY
cat "$out/resources.txt"
