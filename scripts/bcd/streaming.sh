#!/usr/bin/env bash
# SML-BCD streaming report qualification: run and audit. Usage: streaming.sh EVIDENCE_DIR
# Expects target/release/examples/boolean_causal_streaming to be built.
set -euo pipefail
out="$1"
exe=target/release/examples/boolean_causal_streaming
timeout 480s "$exe" > "$out/panel.csv"
for repeat in 0 1 2; do
  if ((repeat % 2 == 0)); then arms=(full direct); else arms=(direct full); fi
  for arm in "${arms[@]}"; do
    bash scripts/bcd/timev.sh "$out/$arm-$repeat.resources.txt" timeout 120s "$exe" "$arm" "$out/$arm-$repeat.bcd"
  done
  cmp "$out/full-$repeat.bcd" "$out/direct-$repeat.bcd"
  cmp "$out/full-0.bcd" "$out/full-$repeat.bcd"
done
python3 - "$out" <<'PY' | tee "$out/audit.txt"
import collections, csv, itertools, statistics, sys, re
from pathlib import Path
out=Path(sys.argv[1])
cases=collections.defaultdict(list)
with (out/"panel.csv").open(newline="") as stream:
    for r in csv.DictReader(stream):
        key=tuple(int(r[k]) for k in ("modular","width","fan_in","horizon","sources"))
        cases[key].append(r)
assert set(cases)=={k for k in itertools.product((0,1),(32,128,256),(3,8),(8,32),(1,16,65)) if k[4]<=k[1]}
print("modular,width,fan_in,horizon,sources,full_median_ns,direct_median_ns,paired_speedup,bytes")
wins=0
for key,rows in sorted(cases.items()):
    assert len(rows)==7
    assert {int(r["repeat"]) for r in rows}==set(range(7))
    for r in rows:
        assert r["first"]==("full" if int(r["repeat"])%2==0 else "direct")
        assert int(r["full_ns"])>0 and int(r["direct_ns"])>0
    sizes={int(r["bytes"]) for r in rows}
    assert len(sizes)==1 and min(sizes)>0
    a=[int(r["full_ns"]) for r in rows]
    b=[int(r["direct_ns"]) for r in rows]
    ratio=statistics.median(x/y for x,y in zip(a,b))
    wins+=ratio>1
    print(*key,statistics.median(a),statistics.median(b),ratio,next(iter(sizes)),sep=",")
print("BCD28_CASES",len(cases),"PAIRED_TRIALS",sum(map(len,cases.values())),"DIRECT_WINS",wins)
for arm in ("full","direct"):
    rss=[]
    for repeat in range(3):
        s=(out/f"{arm}-{repeat}.resources.txt").read_text()
        m=re.search(r"Maximum resident set size \(kbytes\):\s*(\d+)",s)
        assert m
        rss.append(int(m[1]))
    print("BCD28_RSS",arm,*rss,"MEDIAN_KIB",statistics.median(rss))
print("BCD28_ISOLATED_BYTES",(out/"full-0.bcd").stat().st_size)
PY
