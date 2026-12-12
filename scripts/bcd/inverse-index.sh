#!/usr/bin/env bash
# SML-BCD inverse index qualification: run and audit. Usage: inverse-index.sh EVIDENCE_DIR
# Expects target/release/examples/boolean_causal_inverse_index to be built.
set -euo pipefail
out="$1"
bash scripts/bcd/timev.sh "$out/resources.txt" timeout 480s target/release/examples/boolean_causal_inverse_index > "$out/panel.csv"
python3 - "$out" <<'PY' | tee "$out/audit.txt"
import collections, csv, itertools, statistics, sys
from pathlib import Path
out=Path(sys.argv[1])
cases=collections.defaultdict(list)
fields=("width","horizon","sources","pattern","format","queries")
with (out/"panel.csv").open(newline="") as stream:
    for r in csv.DictReader(stream):
        cases[tuple(int(r[k]) for k in fields)].append(r)
assert set(cases)==set(itertools.product((32,128,256),(16,128),(1,16,32),range(4),(1,2),(1,8,32)))
print("width,horizon,sources,pattern,format,queries,linear_median_ns,build_median_ns,query_median_ns,cold_median_ns,paired_cold_speedup,paired_warm_speedup,bytes,index_bytes,candidates,hits")
by_count=collections.defaultdict(list)
for key,rows in sorted(cases.items()):
    assert len(rows)==7
    assert {int(r["repeat"]) for r in rows}==set(range(7))
    for r in rows:
        assert r["first"]==("linear" if int(r["repeat"])%2==0 else "indexed")
        assert all(int(r[k])>0 for k in ("linear_ns","build_ns","query_ns","bytes"))
        assert int(r["index_bytes"])==10272
        assert 0<=int(r["hits"])<=int(r["candidates"])<=key[2]*key[-1]
    assert len({tuple(r[k] for k in ("bytes","index_bytes","candidates","hits")) for r in rows})==1
    scan=[int(r["linear_ns"]) for r in rows]
    build=[int(r["build_ns"]) for r in rows]
    query=[int(r["query_ns"]) for r in rows]
    cold=[a+b for a,b in zip(build,query)]
    cold_ratio=statistics.median(a/b for a,b in zip(scan,cold))
    warm_ratio=statistics.median(a/b for a,b in zip(scan,query))
    by_count[key[-1]].append((cold_ratio,warm_ratio,statistics.median(scan),statistics.median(cold)))
    print(*key,statistics.median(scan),statistics.median(build),statistics.median(query),statistics.median(cold),cold_ratio,warm_ratio,*(rows[0][k] for k in ("bytes","index_bytes","candidates","hits")),sep=",")
for n,rows in sorted(by_count.items()):
    print("BCD33_QUERY_COUNT",n,"CASES",len(rows),"COLD_WINS",sum(r[0]>1 for r in rows),"WARM_WINS",sum(r[1]>1 for r in rows),"SUM_MEDIANS_COLD_RATIO",sum(r[2] for r in rows)/sum(r[3] for r in rows))
print("BCD33_CASES",len(cases),"PAIRED_TRIALS",sum(map(len,cases.values())))
PY
cat "$out/resources.txt"
