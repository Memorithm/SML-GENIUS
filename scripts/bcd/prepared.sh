#!/usr/bin/env bash
# SML-BCD prepared topology qualification: run and audit. Usage: prepared.sh EVIDENCE_DIR
# Expects target/release/examples/boolean_causal_prepared to be built.
set -euo pipefail
out="$1"
bash scripts/bcd/timev.sh "$out/resources.txt" timeout 480s target/release/examples/boolean_causal_prepared > "$out/panel.csv"
python3 - "$out" <<'PY' | tee "$out/audit.txt"
import collections, csv, itertools, statistics, sys
from pathlib import Path
out=Path(sys.argv[1])
cases=collections.defaultdict(list)
with (out/"panel.csv").open(newline="") as stream:
    for r in csv.DictReader(stream):
        key=(*(int(r[x]) for x in ("width","fan_in","horizon","sources")),r["policy"])
        cases[key].append(r)
assert set(cases)==set(itertools.product((32,128),(3,8),(4,16),(1,16),("fixed","unique50")))
print("width,fan_in,horizon,sources,policy,one_shot_median_ns,prepare_median_ns,execute_median_ns,cold_total_median_ns,paired_cold_ratio")
for key,rows in sorted(cases.items()):
    assert len(rows)==7
    assert {int(r["repeat"]) for r in rows}==set(range(7))
    for r in rows:
        assert int(r["panels"])==8
        assert r["first"]==("one_shot" if int(r["repeat"])%2==0 else "prepared")
        assert all(int(r[x])>0 for x in ("one_shot_ns","prepare_ns","execute_ns"))
    one=[int(r["one_shot_ns"]) for r in rows]
    prep=[int(r["prepare_ns"]) for r in rows]
    exe=[int(r["execute_ns"]) for r in rows]
    cold=[p+e for p,e in zip(prep,exe)]
    print(*key,statistics.median(one),statistics.median(prep),
          statistics.median(exe),statistics.median(cold),
          statistics.median(a/b for a,b in zip(one,cold)),sep=",")
print("BCD23_CASES",len(cases),"PAIRED_TRIALS",sum(map(len,cases.values())))
PY
cat "$out/resources.txt"
