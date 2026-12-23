#!/usr/bin/env bash
# Synthetic qualification only, no user journals, network access or model updates.
set -euo pipefail
umask 077
[[ $# == 3 ]] || exit 64
bin=$(realpath -e -- "$1")
image=$(realpath -e -- "$2")
root=$(cd "$(dirname "$0")" && pwd -P)
pin=90daa37b6f4a179f63cec62e303dec9a15d688bae59fa6d90ee2e92a073be5b7
[[ -x $bin && -f $image && $(sha256sum <"$image") == "$pin  -" ]] || exit 65
mkdir -m 700 -- "$3"
cd "$3"
python3 -I "$root/cases.py" .
for mode in off e p a ep ea pa epa oracle; do
    python3 -I "$root/run.py" "$bin" "$image" "$pin" . . industry "$mode" 2 1024
    cut -f2- "industry-2-1024-$mode.out" > "$mode.answers"
done
sha256sum -c - <<'PINS'
a7482cd3bed98bc72536886306f80ed4c60a5c4c7128399934f2e41de746d7a4  off.answers
a7482cd3bed98bc72536886306f80ed4c60a5c4c7128399934f2e41de746d7a4  e.answers
f24ab3ec7f6aa2b4e98ebd2cf96f1b54e103719112a98a31735d56b03c8f1fcb  p.answers
59719322fe3b1cc56022fc343dff1f53710d7ef669baca21de21057e3bd8430d  a.answers
f24ab3ec7f6aa2b4e98ebd2cf96f1b54e103719112a98a31735d56b03c8f1fcb  ep.answers
59719322fe3b1cc56022fc343dff1f53710d7ef669baca21de21057e3bd8430d  ea.answers
b1166fdb334d46b14575fe2699a03338d23cabadcb2a30f579a683b9ccecb4ea  pa.answers
b1166fdb334d46b14575fe2699a03338d23cabadcb2a30f579a683b9ccecb4ea  epa.answers
e82ea445b6e93d2d1e9f988406df7c1bb18127b089cefc75c5c92131d14db6e6  oracle.answers
PINS
# Same source passages, excluding non-factual candidates and typed metadata.
awk -F '\t' '$1!="Z" && $1!="H"' industry.in >ordinary.in
"$bin" --a23-read "$image" "$pin" ccos ordinary.in | cut -f2- >reference.answers
cmp off.answers reference.answers
"$bin" --a24-read "$image" "$pin" epa 2 1024 industry.in 2>restart.log | cut -f2- >restart.answers
cmp epa.answers restart.answers
cmp <(grep $'^a24\t' restart.log) <(grep $'^a24\t' industry-2-1024-epa.log)
if "$bin" --a24-read "$image" "$(printf '%064d' 0)" epa 2 1024 industry.in; then exit 66; fi
python3 -I "$root/score.py" . . industry 2 1024 >report.txt
grep -E '^industry-2-1024-off 144 ok 71 ' report.txt
grep -E '^industry-2-1024-epa 144 ok 132 ' report.txt
sha256sum ./*.answers report.txt industry-2-1024.tsv >COMPLETE
# Regression for the global 16-body limit. Keep all passages short enough
# that the byte allowance cannot obscure a missing reference reservation.
python3 -I - <<'PY' >saturation.in
import json
edges = [dict(predicate=5, to=i+1, negated=False, **{"from":i}) for i in (1,2)]
labels = dict(topic="filter", analogy=dict(domain=2,edges=edges), target=dict(domain=1,edges=edges))
for count in (0,1,16):
    for i in range(18):
        print("M",i,"filter test",sep="\t")
    for i in range(count):
        print("H",json.dumps(labels),f"candidate {i}",sep="\t")
    print("Q","-","Which filter?",sep="\t")
PY
"$bin" --a24-read "$image" "$pin" a 1 1024 saturation.in >saturation.out 2>saturation.log
python3 -I - <<'PY'
with open("saturation.log") as f:
    rows=[line.split("\t") for line in f if line.startswith("a24\t")]
with open("saturation.out") as f:
    for count, trace, line in zip((0,1,16),rows,f,strict=True):
        refs=line.split("\t")[6]
        assert int(trace[4])==count
        assert (len(refs.split(",")) if refs else 0)==16-count
PY
cut -f2- saturation.out >saturation.answers
sha256sum saturation.answers >>COMPLETE
