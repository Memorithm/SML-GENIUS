#!/usr/bin/env bash
# One process per variant. No test annotation is used to fit or predict.
set -euo pipefail
umask 077
export LC_ALL=C
[[ $# == 3 && $3 =~ ^[0-9a-f]{64}$ ]] || exit 2
protocol=$(cd "$(dirname "$0")" && pwd)
readonly protocol
readonly engine=$1 bank=$2 pin=$3
for manifest in corpora extra paired; do
  sha256sum --quiet --strict --check "$protocol/$manifest.sha256"
done
for arm in off pilot 64 512 4096 12500 lexical roles guarded full shadow selection relations joint conservative blind-joint swap-joint; do
  "$engine" test-relations "$bank" "$pin" "$arm"
done
"$engine" review-relations "$pin"
