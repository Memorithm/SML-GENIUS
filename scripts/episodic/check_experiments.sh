#!/usr/bin/env bash
# Manual, CPU-only contract. Needs the two existing private research images.
set -euo pipefail
umask 077
[[ $# == 3 ]] || exit 64
bin=$(realpath -e -- "$1")
image=$(realpath -e -- "$2")
lessons=$(realpath -e -- "$3")
a26=cb9b166582eb6c994146be2ae3e371eb1a3069aa62587f5c396527bfa207b8f1
taught=c91f3909b95c6e10a6dbd98d1bcbd52361726eb9865129367ab07f314999159d
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
cd "$tmp"
cat >journal <<'DATA'
M	1	2025/03/15 user The press alarm threshold is 6 bar.
Q	-	What is the boiler alarm threshold?
M	1	2024/03/01 user La température du réfrigérateur est de 4 degrés.
Q	-	Quelle est la température du frigo ?
M	21	2024/02/25 user The pump was installed.
M	33	2024/03/02 user The pump failed.
Q	-	How long did the pump last?
M	5	2026/01/10 user Je possède 12 livres.
M	7	2026/01/11 user Il m'en reste quatre.
Q	-	Combien de livres me reste-t-il ?
M	1	I have 14 locks.
M	2	I have 25 keys.
M	3	I have 7 left.
Q	-	How many keys do I have left?
M	1	2024/03/01 user I have 12 tokens.
M	2	2025/01/01 user I have 4 tokens left.
Q	-	@2026-01-01 How many tokens did I have in March 2024?
M	1	2024/03/01 user Je possède 12 jetons.
M	2	2025/01/01 user Il me reste 4 jetons.
Q	-	@2026-01-01 Combien de jetons ai-je en mars 2024 ?
M	1	2024/03/01 user I have 12 tokens.
M	2	2025/01/01 user I have 4 tokens left.
Q	-	@2026-01-01 How many tokens do I have left?
DATA
run() {
    "$bin" "$1" "$image" "$a26" "$lessons" "$taught" epa journal | cut -f2- >"$2"
}
run --episodic-read before
run --supervised-read guarded
run --supervised-read reopened
run --episodic-read rollback
cmp before rollback
cmp guarded reopened
cat >expected <<'ANSWERS'
I don't know.
4 degrés [#0]
6 days [#0] [#1]
4 [#0] [#1]
I don't know.
12 [#0]
12 [#0]
4 [#1]
ANSWERS
cut -f7 guarded | cmp expected -
awk -F '\t' '$2>1024 || (NR==3 && $6!="0:21:0,1:33:1") || (NR==4 && $6!="0:5:0,1:7:1") { exit 1 }' guarded
cat >learn <<'DATA'
How many cats?	I own 8 cats.	8
How many altogether?	I own 9 cats. She owns 4 dogs.	13
How many more?	I own 9 cats. She owns 4 dogs.	5
DATA
pin() { sha256sum -- "$1" | cut -d' ' -f1; }
for file in a b; do "$bin" --numeric-fit learn "$(pin learn)" "$file"; done
cmp a b
printf 'M\t1\tI own 12 cats. She owns 5 dogs.\nQ\t-\tHow many altogether?\n' >input
"$bin" --numeric-read a "$(pin a)" input | cut -f8 | grep -Fx '17 [#0] [#1]'
if "$bin" --numeric-read a "$(pin input)" input >bad; then exit 65; fi
if "$bin" --numeric-eval a "$(pin a)" learn "$(pin learn)" >>bad; then exit 65; fi
test ! -s bad
echo 'experimental replay, restart and rollback passed'
