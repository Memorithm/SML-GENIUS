#!/usr/bin/env bash
# One direct and one verified fit, identical frozen corpus. No external
# evaluator, model data or previous checkpoint supplied to either arm.
set -euo pipefail
umask 077
engine=$1
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
"$engine" train train-en train-fr "$tmp/direct.base" "$tmp/direct.trial" > "$tmp/direct.log"
"$engine" train-g25 train-en train-fr base.bin trial.bin > "$tmp/dense.log"
cmp "$tmp/direct.base" base.bin
cmp "$tmp/direct.trial" trial.bin
grep -v '^g25 ' "$tmp/dense.log" > "$tmp/reloaded.log"
cmp "$tmp/direct.log" "$tmp/reloaded.log"
# Digests were frozen before implementing the verified arm, in SML #1295.
echo 'ed1d70c093baa6ce749b9d7e550d3dab219d492ef955539833d6f1dbbee763bb  base.bin' | sha256sum --strict --check --quiet
echo 'ebff3676c63669a137f7c933b2013bbd1d9f396e61e34723728cfc77ace63fc7  trial.bin' | sha256sum --strict --check --quiet
cat "$tmp/dense.log"
echo "g25 parity=exact qualified=0 promotion=none"
