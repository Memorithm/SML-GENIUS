#!/usr/bin/env bash
# SML-BCD unique frontier comparison: run and audit. Usage: unique-frontier.sh EVIDENCE_DIR
# Expects target/release/examples/boolean_causal_thresholds to be built.
set -euo pipefail
out="$1"
bash scripts/bcd/timev.sh "$out/resources.txt" timeout 480s target/release/examples/boolean_causal_thresholds --unique-comparison > "$out/panel.csv"
python3 - "$out" <<'PY' | tee "$out/audit.txt"
import collections, csv, itertools, statistics, sys
from fractions import Fraction
from pathlib import Path
out = Path(sys.argv[1])
policies = tuple(range(0, 201, 10))
expected = set((f,s,w,h,n) for f,s,w,h,n in itertools.product(
    range(4),(7,17),(32,128),(8,24),(1,16,64)) if n<=w)
groups = collections.defaultdict(list)
with (out/"panel.csv").open(newline="") as stream:
    for row in csv.DictReader(stream):
        r = {k:int(v) for k,v in row.items()}
        key = tuple(r[k] for k in ("family","seed","width","horizon","sources"))
        groups[key].append(r)
assert set(groups)==expected
medians={}
for key,rows in groups.items():
    f,s,w,h,n=key
    assert len(rows)==441
    assert len({(r["repeat"],r["threshold"]) for r in rows})==441
    assert len({(r["repeat"],r["position"]) for r in rows})==441
    for r in rows:
        assert 0<=r["repeat"]<21 and 0<=r["position"]<21
        assert r["threshold"]==policies[(r["repeat"]+r["position"])%21]
        assert r["elapsed_ns"]>0
        assert all(v>=0 for v in r.values())
        batches=(n+63)//64
        assert r["sparse_steps"]+r["dense_steps"]+r["extinct_steps"]==batches*h
        assert r["baseline_calls"]==h*(w+1)
        assert r["word_calls"]<=batches*h*(w+1)
        assert r["changed_coordinates"]<=w*h*n
        if r["threshold"]<=100:
            assert r["unique_weight_lookups"]==r["duplicate_targets"]==0
        else:
            assert r["degree_lookups"]==0
            assert r["unique_weight_lookups"]+r["duplicate_targets"]==r["edge_visits"]
        if r["threshold"]==0:
            assert r["dense_steps"]==r["degree_lookups"]==r["mode_switches"]==0
    assert len({r["changed_coordinates"] for r in rows})==1
    medians[key]={p:statistics.median(r["elapsed_ns"] for r in rows if r["threshold"]==p) for p in policies}
with (out/"medians.csv").open("w",newline="") as stream:
    writer=csv.writer(stream)
    writer.writerow(["family","seed","width","horizon","sources",*policies])
    for key,m in sorted(medians.items()):
        writer.writerow([*key,*(m[p] for p in policies)])
print("heldout_family,arm,policy,baseline_ns,selected_ns,slower_cases")
for family in range(4):
    train=[f for f in range(4) if f!=family]
    test=[m for k,m in medians.items() if k[0]==family]
    ratios={p:[Fraction(sum(m[p] for k,m in medians.items() if k[0]==f),
                        sum(m[0] for k,m in medians.items() if k[0]==f))
               for f in train] for p in policies[1:]}
    for arm,allowed in (("weighted",policies[1:11]),("unique",policies[11:])):
        eligible=[p for p in allowed if max(ratios[p])<=Fraction(9,10)]
        p=min(eligible,key=lambda p:(max(ratios[p]),p)) if eligible else 0
        print(family,arm,p,sum(m[0] for m in test),sum(m[p] for m in test),
              sum(m[p]>m[0] for m in test),sep=",")
print("BCD22_CASES",len(groups),"TIMED_ROWS",sum(map(len,groups.values())))
PY
cat "$out/resources.txt"
