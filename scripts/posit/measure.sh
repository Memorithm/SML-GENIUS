#!/usr/bin/env bash
# Run after replay.sh. Each arm gets each position once. Compare every
# prediction to the frozen, paired run before accepting its timings.
set -euo pipefail
umask 077
engine=$1
protocol=$(cd "$(dirname "$0")" && pwd)
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
base=ed1d70c093baa6ce749b9d7e550d3dab219d492ef955539833d6f1dbbee763bb
trial=ebff3676c63669a137f7c933b2013bbd1d9f396e61e34723728cfc77ace63fc7
sha256sum --quiet --strict --check "$protocol/corpora.sha256"
modes=(off observe apply)
for r in 0 1 2; do
  for stem in held-en held-fr; do
    for i in 0 1 2; do
      mode=${modes[(r+i)%3]}
      file=trial.bin pin=$trial
      if [[ $mode == off ]]; then file=base.bin pin=$base; fi
      out="$scratch/$r-$stem.$mode"
      receipt=$("$engine" predict "$mode" "$file" "$pin" "$stem.input" "$out")
      cmp "$out" "$stem.$mode"
      echo "round=$r stem=$stem $receipt"
    done
  done
done
