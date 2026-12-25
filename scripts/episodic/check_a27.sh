#!/usr/bin/env bash
# Check the actual release reader, images and already-seen journal in place.
# Supply independent pins. This is a read-only diagnostic, never a trainer.
set -euo pipefail
umask 077
[[ $# == 8 ]] || { echo 'BINARY SHA256 IMAGE SHA256 EPISODIC SHA256 JOURNAL SHA256' >&2; exit 64; }
root=$(cd "$(dirname "$0")" && pwd -P)
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
verify() {
    while (( $# )); do
        [[ -f $1 && ! -L $1 && $2 =~ ^[0-9a-f]{64}$ && $(sha256sum <"$1") == "$2  -" ]] || exit 65
        shift 2
    done
}
verify "$@"
[[ -x $1 ]] || exit 65
bin=$1
img=$3
ip=$4
epi=$5
ep=$6
src=$7
pair=("$img" "$ip" "$epi" "$ep")
run() {
    local name=$1
    shift
    "$bin" "$@" "$src" >"$tmp/$name" 2>"$tmp/$name.log"
}
run normal --a26-read "${pair[@]}"
run explicit --supervised-read "${pair[@]}" epa
run alias --a27-read "${pair[@]}"
run legacy --a26-read "$img" "$ip" epa 2 1024
run baseline --a26-baseline-read "$img" "$ip" epa 2 1024
run candidate --a27-candidate-read "${pair[@]}"
grep -Fxq 'a26_profile=checked_episodic_epa' "$tmp/normal.log"
grep -Fxq 'a26_profile=baseline_explicit; prefer --a26-baseline-read for replay' "$tmp/legacy.log"
grep -Fxq 'a26_profile=candidate_checked_epa weights=unchanged' "$tmp/candidate.log"
python3 -I "$root/qualify_a27.py" parity "$tmp/normal" "$tmp/explicit" "$tmp/alias"
python3 -I "$root/qualify_a27.py" parity "$tmp/legacy" "$tmp/baseline"
expected=$(awk -F '\t' '$1=="Q"||$1=="N"||$1=="R" {n++} END {print n+0}' "$src")
for arm in normal legacy candidate; do
    [[ $(wc -l <"$tmp/$arm") == "$expected" ]]
    awk -F '\t' 'NF!=8 || $3!~/^[0-9]+$/ || $3>1024 {exit 1}' "$tmp/$arm"
done
bad=$(printf '%064d' 0)
for mode in --a26-read --a27-read --a27-candidate-read; do
    for i in 0 1 2 3; do
        args=("${pair[@]}")
        if ((i % 2)); then args[i]=$bad; else args[i]=-; fi
        if run invalid "$mode" "${args[@]}"; then exit 66; fi
        [[ ! -s $tmp/invalid ]]
    done
done
verify "$@"
printf 'reader_verified rows=%d training_authorized=false\n' "$expected"
