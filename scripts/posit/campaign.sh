#!/usr/bin/env bash
# Run in a private, prepared working directory. One process per arm, no
# labels supplied to predict, immutable per-row predictions before review.
set -euo pipefail
umask 077
export LC_ALL=C
readonly protocol=$(cd "$(dirname "$0")" && pwd)
[[ $# == 3 && $3 =~ ^[0-9a-f]{64}$ ]] || exit 2
readonly engine=$1 bank=$2 pin=$3
sha256sum --quiet --strict --check "$protocol/corpora.sha256"
sha256sum --quiet --strict --check "$protocol/extra.sha256"
for arm in off pilot observe lexical roles full guarded blind shuffle 64 512 4096 12500; do
  "$engine" predict "$bank" "$pin" "$arm"
done
"$engine" mask "$bank" "$pin"
"$engine" review "$pin"
