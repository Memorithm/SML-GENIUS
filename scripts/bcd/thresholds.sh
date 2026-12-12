#!/usr/bin/env bash
# SML-BCD dynamic threshold qualification: run and audit. Usage: thresholds.sh EVIDENCE_DIR
# Expects target/release/examples/boolean_causal_thresholds to be built.
set -euo pipefail
out="$1"
bash scripts/bcd/timev.sh "$out/resources.txt" timeout 480s target/release/examples/boolean_causal_thresholds > "$out/panel.csv"
python3 - "$out/panel.csv" "$out" <<'PY'
import collections, csv, itertools, statistics, sys
from pathlib import Path
thresholds = tuple(range(0, 101, 10))
expected = set((f,s,w,h,n) for f,s,w,h,n in itertools.product(
    range(4),(3,11),(32,128),(8,24),(1,16,64)) if n<=w)
groups = collections.defaultdict(list)
with open(sys.argv[1], newline="") as stream:
    for row in csv.DictReader(stream):
        r = {k:int(v) for k,v in row.items()}
        key = tuple(r[k] for k in ("family","seed","width","horizon","sources"))
        groups[key].append(r)
assert set(groups)==expected
medians = {}
for key, rows in groups.items():
    f,s,w,h,n = key
    assert len(rows)==121
    assert len({(r["repeat"],r["threshold"]) for r in rows})==121
    assert len({(r["repeat"],r["position"]) for r in rows})==121
    for r in rows:
        assert 0<=r["repeat"]<11 and 0<=r["position"]<11
        assert r["threshold"]==thresholds[(r["repeat"]+r["position"])%11]
        assert r["elapsed_ns"]>0
        assert all(v>=0 for v in r.values())
        batches=(n+63)//64
        assert r["sparse_steps"]+r["dense_steps"]+r["extinct_steps"]==batches*h
        assert r["baseline_calls"]==h*(w+1)
        assert r["word_calls"]<=batches*h*(w+1)
        assert r["changed_coordinates"]<=w*h*n
        if r["threshold"]==0:
            assert r["dense_steps"]==r["degree_lookups"]==r["mode_switches"]==0
    assert len({r["changed_coordinates"] for r in rows})==1
    medians[key]={p:statistics.median(r["elapsed_ns"] for r in rows if r["threshold"]==p) for p in thresholds}
out=Path(sys.argv[2])
with (out/"medians.csv").open("w",newline="") as stream:
    writer=csv.writer(stream)
    writer.writerow(["family","seed","width","horizon","sources",*thresholds])
    for key,m in sorted(medians.items()):
        writer.writerow([*key,*(m[p] for p in thresholds)])
# Fixed rule: fit one threshold on other families, relative to
# fixed sparse. Require >=10% aggregate saving on each training
# family, then minimize worst family ratio. Zero is fallback.
print("family,threshold,heldout_cases,baseline_ns,selected_ns,slower_cases")
for family in range(4):
    train=[f for f in range(4) if f!=family]
    ratios={p:[sum(m[p] for k,m in medians.items() if k[0]==f)/
               sum(m[0] for k,m in medians.items() if k[0]==f)
               for f in train] for p in thresholds[1:]}
    eligible=[p for p in thresholds[1:] if max(ratios[p])<=0.9]
    p=min(eligible,key=lambda p:(max(ratios[p]),p)) if eligible else 0
    test=[m for k,m in medians.items() if k[0]==family]
    print(family,p,len(test),sum(m[0] for m in test),sum(m[p] for m in test),
          sum(m[p]>m[0] for m in test),sep=",")
print("BCD20_CASES",len(groups),"TIMED_ROWS",sum(map(len,groups.values())))
PY
cat "$out/resources.txt"
