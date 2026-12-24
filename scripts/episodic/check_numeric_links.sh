#!/usr/bin/env bash
set -euo pipefail
umask 077
[[ $# == 1 ]] || exit 64
pin() { sha256sum <"$1" | cut -d' ' -f1; }
bin=$(realpath -e -- "$1")
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
cd "$tmp"
cat >train <<'TRAIN'
How many crates does Mia own?	Mia owns 11 crates. The ship is 82 feet long. Ben owns 7 crates.	11
How many crates altogether?	Mia owns 11 crates. The ship is 82 feet long. Ben owns 7 crates.	18
How many more crates does Mia have than Ben?	Mia owns 11 crates. The ship is 82 feet long. Ben owns 7 crates.	4
How many crates altogether?	The vessel is 43 feet long. Ben owns 6 crates. Mia owns 15 crates.	21
How many more crates does Mia have than Ben?	The vessel is 43 feet long. Ben owns 6 crates. Mia owns 15 crates.	9
TRAIN
cat >journal <<'JOURNAL'
M	7	Mia owns 17 crates. The ship is 91 feet long. Ben owns 8 crates.
Q	-	How many crates altogether?
M	7	Mia owns 17 crates. The ship is 91 feet long. Ben owns 8 crates.
Q	-	How many more crates does Mia have than Ben?
M	7	The vessel is 37 feet long. Ben owns 8 crates. Mia owns 17 crates.
Q	-	How many crates altogether?
M	7	Mia owns 17 crates. The ship is 91 feet long. Ben owns 8 crates.
Q	-	How many crates does Mia own?
JOURNAL
"$bin" --numeric-fit train "$(pin train)" old
test "$(pin old)" = d1a6d8a1867ee3c839e1d91fb357f3ddca1a3b904892b6f0b6e33f553376217d
for model in linked repeat; do
    "$bin" --numeric-fit-linked train "$(pin train)" "$model"
    "$bin" --numeric-read "$model" "$(pin "$model")" journal | cut -f2- >"$model.out"
done
cmp linked repeat
cmp linked.out repeat.out
cat >answers <<'EXPECTED'
25 [#0] [#2]
9 [#0] [#2]
25 [#1] [#2]
17 [#0]
EXPECTED
cut -f7 linked.out | cmp answers -
awk -F '\t' 'NR==1 && ($4!="sum" || $6!="0:7:0,2:7:2") {exit 1}
    NR==2 && $4!="absolute_gap" {exit 1}
    NR==3 && $6!="1:7:1,2:7:2" {exit 1}
    $2>1024 {exit 1}' linked.out
"$bin" --numeric-read old "$(pin old)" journal | cut -f8 | cmp answers -
if "$bin" --numeric-read linked "$(pin old)" journal >bad; then exit 65; fi
if "$bin" --numeric-eval linked "$(pin linked)" train "$(pin train)" >>bad; then exit 65; fi
head -c 524328 linked >truncated
if "$bin" --numeric-read truncated "$(pin truncated)" journal >>bad; then exit 65; fi
test ! -s bad
echo 'linked argument replay, version checks and rollback passed'
