#!/usr/bin/env bash
# Run after train.py. Everything outside the repository is a private working copy.
set -euo pipefail
d=$1
split=$2
policy=$3
lean=$4
router=$5
pin=$(sha256sum "$policy" | cut -d' ' -f1)
receipt=()
case "$split" in
  dev) ;;
  test)
    grep -Fx "$pin  $policy" "$d/freeze" >/dev/null
    receipt=(--frozen "$d/freeze")
    python3 scripts/langlands_minif2f/extract.py "$d/port" "$d/original" \
      --split test "${receipt[@]}" --out "$d/test"
    ;;
  *) exit 2 ;;
esac
out=$d/answers-$split
tasks=$d/$split/tasks.jsonl
/usr/bin/time -v "$router" propose "$policy" "$pin" "$tasks" "$out"
args=()
for a in static fixed linear blind learned omega; do
  args+=(--also "$out/$a" "$out/$a.out")
done
python3 scripts/langlands_minif2f/check.py "$tasks" "$out/base" "$out/base.out" \
  "${args[@]}" --lean "$lean" --mathlib "$d/mathlib" --memory-mib 8192 "${receipt[@]}"
python3 scripts/langlands_lean/pairs.py "$out"
